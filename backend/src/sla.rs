//! SLAs: response and resolution targets per priority (migration 0037), a
//! due date on every ticket, and warnings before and when it is missed.
//!
//! The database keeps the dates right (triggers in 0037): `respond_by` and
//! `due_at` follow the priority's targets from when the ticket was opened,
//! unless the due date was set by hand; `responded_at` is the first note or
//! the first move out of *open*. This module reads them as states for the
//! UI and search, lets admins set the targets, and sends the notifications.

use axum::{extract::State, routing::get, Json, Router};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    notifications::{self, Kind, Who},
    tickets::format_id,
    users::require_admin,
    AppState,
};

/// How often due dates are checked.
const EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// SQL (on `tickets t`) for the resolution state: `on_track`, `due_soon`
/// (past the warning share of the time to the due date), `overdue`, and for
/// done tickets `met` or `missed`; NULL without a due date. A macro, so the
/// ticket SELECT can include it at compile time.
macro_rules! sla_state_sql {
    () => {
        "CASE
           WHEN t.due_at IS NULL THEN NULL
           WHEN t.status IN ('resolved', 'closed') THEN
             CASE WHEN COALESCE(t.resolved_at, t.closed_at, t.updated_at) <= t.due_at THEN 'met' ELSE 'missed' END
           WHEN t.due_at <= strftime('%Y-%m-%dT%H:%M:%SZ', 'now') THEN 'overdue'
           WHEN julianday('now') >= julianday(t.created_at) + (julianday(t.due_at) - julianday(t.created_at))
                * (SELECT sla_warn_percent FROM ticket_settings WHERE id = 1) / 100.0 THEN 'due_soon'
           ELSE 'on_track'
         END"
    };
}

/// SQL (on `tickets t`) for the response state: `pending`, `overdue`,
/// `met` or `missed`; NULL without a response target (or once done without
/// a response).
macro_rules! sla_response_state_sql {
    () => {
        "CASE
           WHEN t.respond_by IS NULL THEN NULL
           WHEN t.responded_at IS NOT NULL THEN CASE WHEN t.responded_at <= t.respond_by THEN 'met' ELSE 'missed' END
           WHEN t.status IN ('resolved', 'closed') THEN NULL
           WHEN t.respond_by <= strftime('%Y-%m-%dT%H:%M:%SZ', 'now') THEN 'overdue'
           ELSE 'pending'
         END"
    };
}
pub(crate) use {sla_response_state_sql, sla_state_sql};

pub fn state_sql() -> String {
    sla_state_sql!().to_string()
}

#[cfg(test)]
pub fn response_state_sql() -> String {
    sla_response_state_sql!().to_string()
}

/// A due date from the API: any RFC 3339 time, stored as UTC.
pub fn parse_due(v: &str) -> AppResult<String> {
    DateTime::parse_from_rfc3339(v.trim())
        .map(|d| d.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Secs, true))
        .map_err(|_| AppError::BadRequest("due_at must be a date and time such as 2026-12-31T17:00:00Z".into()))
}

/// SQL for a ticket's due date from its priority's target (`t` is the
/// ticket).
pub const TARGET_DUE_SQL: &str = "(SELECT strftime('%Y-%m-%dT%H:%M:%SZ', t.created_at, '+' || s.resolve_minutes || ' minutes')
       FROM sla_targets s WHERE s.priority = t.priority AND s.resolve_minutes IS NOT NULL)";

#[derive(Serialize, Deserialize, sqlx::FromRow, Clone, Debug, PartialEq)]
pub struct Target {
    pub priority: i64,
    pub response_minutes: Option<i64>,
    pub resolve_minutes: Option<i64>,
}

#[derive(Serialize, Deserialize)]
pub struct Settings {
    /// Warn once this share (1–99 %) of the time to the due date has passed.
    pub warn_percent: i64,
    /// P1 to P4.
    pub targets: Vec<Target>,
}

async fn load(db: &sqlx::SqlitePool) -> AppResult<Settings> {
    Ok(Settings {
        warn_percent: sqlx::query_scalar("SELECT sla_warn_percent FROM ticket_settings WHERE id = 1").fetch_one(db).await?,
        targets: sqlx::query_as("SELECT priority, response_minutes, resolve_minutes FROM sla_targets ORDER BY priority")
            .fetch_all(db)
            .await?,
    })
}

/// GET /api/sla: anyone signed in.
async fn get_settings(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Settings>> {
    Ok(Json(load(&state.db).await?))
}

/// PUT /api/sla (admin). Tickets that aren't done and whose due date isn't
/// set by hand move to the new targets.
async fn put_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<Settings>,
) -> AppResult<Json<Settings>> {
    require_admin(&me)?;
    if !(1..=99).contains(&req.warn_percent) {
        return Err(AppError::BadRequest("warn_percent must be 1 to 99".into()));
    }
    // A year is plenty for any target, and keeps the date maths sane.
    const MAX: i64 = 366 * 24 * 60;
    for t in &req.targets {
        crate::priority::check_priority(t.priority)?;
        for m in [t.response_minutes, t.resolve_minutes].into_iter().flatten() {
            if !(1..=MAX).contains(&m) {
                return Err(AppError::BadRequest("targets must be from 1 minute to 366 days".into()));
            }
        }
    }
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    sqlx::query("UPDATE ticket_settings SET sla_warn_percent = ? WHERE id = 1").bind(req.warn_percent).execute(&mut *tx).await?;
    for t in &req.targets {
        sqlx::query("UPDATE sla_targets SET response_minutes = ?, resolve_minutes = ? WHERE priority = ?")
            .bind(t.response_minutes)
            .bind(t.resolve_minutes)
            .bind(t.priority)
            .execute(&mut *tx)
            .await?;
    }
    let moved = sqlx::query(&format!(
        "UPDATE tickets AS t SET
           respond_by = (SELECT strftime('%Y-%m-%dT%H:%M:%SZ', t.created_at, '+' || s.response_minutes || ' minutes')
                         FROM sla_targets s WHERE s.priority = t.priority AND s.response_minutes IS NOT NULL),
           due_at = {TARGET_DUE_SQL}
         WHERE t.status NOT IN ('resolved', 'closed') AND NOT t.due_by_hand"
    ))
    .execute(&mut *tx)
    .await?
    .rows_affected();
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    if moved > 0 {
        state.live.tickets_changed();
    }
    Ok(Json(load(&state.db).await?))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_settings).put(put_settings))
}

/// "in 45 min", "2 h ago": how far `due` is from now, for notifications.
fn relative(due: &str, now: DateTime<Utc>) -> String {
    let Ok(due) = DateTime::parse_from_rfc3339(due) else { return due.to_string() };
    let mins = (due.with_timezone(&Utc) - now).num_minutes();
    let span = |m: i64| match m {
        m if m < 60 => format!("{m} min"),
        m if m < 48 * 60 => format!("{} h", m / 60),
        m => format!("{} days", m / (24 * 60)),
    };
    if mins >= 0 { format!("in {}", span(mins)) } else { format!("{} ago", span(-mins)) }
}

/// Sends what is due: a warning for tickets past the warning share of their
/// time, and a breach notice for tickets past their due date, each once per
/// due date, to the assignee or else the assignment group's members.
/// Returns how many tickets were notified.
pub async fn check(state: &AppState) -> anyhow::Result<usize> {
    let st = state_sql();
    let due: Vec<(i64, String, String, Option<i64>, Option<i64>)> = sqlx::query_as(&format!(
        "SELECT t.id, {st} AS state, t.due_at, t.assignee_id, t.assignment_group_id
         FROM tickets t
         WHERE t.status NOT IN ('resolved', 'closed') AND t.due_at IS NOT NULL
           AND (({st}) = 'overdue' AND t.sla_breached_at IS NULL
                OR ({st}) = 'due_soon' AND t.sla_warned_at IS NULL)"
    ))
    .fetch_all(&state.db)
    .await?;
    if due.is_empty() {
        return Ok(0);
    }
    let system: i64 = sqlx::query_scalar(crate::users::SYSTEM_USER_SQL).fetch_one(&state.db).await?;
    let now = Utc::now();
    for (id, st, due_at, assignee, group) in &due {
        let breached = st == "overdue";
        // Mark first, so a failure to notify never means a flood later.
        sqlx::query(if breached {
            "UPDATE tickets SET sla_breached_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
                                sla_warned_at = COALESCE(sla_warned_at, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
             WHERE id = ?"
        } else {
            "UPDATE tickets SET sla_warned_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?"
        })
        .bind(id)
        .execute(&state.db)
        .await?;
        crate::hooks_out::sla(
            state,
            *id,
            breached,
            if breached { format!("was due {}", relative(due_at, now)) } else { format!("due {}", relative(due_at, now)) },
        );
        let who = match (assignee, group) {
            (Some(u), _) => Who::User(*u),
            (None, Some(g)) => Who::GroupMembers(*g),
            (None, None) => continue,
        };
        let detail = if breached {
            format!("Overdue: was due {}", relative(due_at, now))
        } else {
            format!("Due {}", relative(due_at, now))
        };
        let kind = if breached { Kind::SlaBreached } else { Kind::SlaWarning };
        notifications::notify_as(state, who, *id, kind, system, detail);
    }
    tracing::info!(
        "SLA: {} ticket(s) due soon or overdue: {}",
        due.len(),
        due.iter().map(|d| format_id(d.0)).collect::<Vec<_>>().join(", ")
    );
    Ok(due.len())
}

/// Checks due dates at start-up and then every minute.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(EVERY);
        loop {
            tick.tick().await;
            if let Err(e) = check(&state).await {
                tracing::error!("checking SLAs failed: {e:?}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn db() -> sqlx::SqlitePool {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        db
    }

    /// A ticket opened `ago_min` minutes ago with this priority.
    async fn ticket(db: &sqlx::SqlitePool, priority: i64, ago_min: i64) -> i64 {
        sqlx::query(
            "INSERT INTO tickets (title, priority, created_at)
             VALUES ('t', ?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || ? || ' minutes'))",
        )
        .bind(priority)
        .bind(ago_min)
        .execute(db)
        .await
        .unwrap()
        .last_insert_rowid()
    }

    async fn states(db: &sqlx::SqlitePool, id: i64) -> (Option<String>, Option<String>) {
        sqlx::query_as(&format!("SELECT {}, {} FROM tickets t WHERE t.id = ?", state_sql(), response_state_sql()))
            .bind(id)
            .fetch_one(db)
            .await
            .unwrap()
    }

    async fn dates(db: &sqlx::SqlitePool, id: i64) -> (Option<String>, Option<String>, bool) {
        sqlx::query_as("SELECT respond_by, due_at, due_by_hand FROM tickets WHERE id = ?").bind(id).fetch_one(db).await.unwrap()
    }

    #[tokio::test]
    async fn due_dates_follow_the_priority() {
        let db = db().await;
        // P1: respond in 15 min, resolve in 4 h (240 min).
        let t = ticket(&db, 1, 0).await;
        let (respond_by, due, _) = dates(&db, t).await;
        let created: String = sqlx::query_scalar("SELECT created_at FROM tickets WHERE id = ?").bind(t).fetch_one(&db).await.unwrap();
        let mins = |a: &str, b: &str| {
            (DateTime::parse_from_rfc3339(b).unwrap() - DateTime::parse_from_rfc3339(a).unwrap()).num_minutes()
        };
        assert_eq!(mins(&created, &respond_by.unwrap()), 15);
        assert_eq!(mins(&created, &due.clone().unwrap()), 240);
        // P4: 5 days.
        sqlx::query("UPDATE tickets SET priority = 4 WHERE id = ?").bind(t).execute(&db).await.unwrap();
        assert_eq!(mins(&created, &dates(&db, t).await.1.unwrap()), 7200);
        // Set by hand: the priority no longer moves it.
        sqlx::query("UPDATE tickets SET due_by_hand = 1, due_at = '2030-01-01T00:00:00Z' WHERE id = ?").bind(t).execute(&db).await.unwrap();
        sqlx::query("UPDATE tickets SET priority = 2 WHERE id = ?").bind(t).execute(&db).await.unwrap();
        assert_eq!(dates(&db, t).await.1.as_deref(), Some("2030-01-01T00:00:00Z"));
    }

    #[tokio::test]
    async fn states_over_time_and_response() {
        let db = db().await;
        // P3: respond in 4 h, resolve in 3 days (4320 min); warn at 80 %.
        let fresh = ticket(&db, 3, 10).await;
        let soon = ticket(&db, 3, 3600).await; // 83 % of the way
        let late = ticket(&db, 3, 5000).await;
        assert_eq!(states(&db, fresh).await, (Some("on_track".into()), Some("pending".into())));
        assert_eq!(states(&db, soon).await, (Some("due_soon".into()), Some("overdue".into())));
        assert_eq!(states(&db, late).await.0.as_deref(), Some("overdue"));
        // A note is a response; resolving in time meets the target.
        sqlx::query("INSERT INTO ticket_notes (ticket_id, body) VALUES (?, 'on it')").bind(fresh).execute(&db).await.unwrap();
        sqlx::query("UPDATE tickets SET status = 'resolved', resolved_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
            .bind(fresh)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(states(&db, fresh).await, (Some("met".into()), Some("met".into())));
        // Moving out of open is a response too (late, here).
        sqlx::query("UPDATE tickets SET status = 'in_progress' WHERE id = ?").bind(soon).execute(&db).await.unwrap();
        assert_eq!(states(&db, soon).await.1.as_deref(), Some("missed"));
    }

    #[tokio::test]
    async fn notified_once_per_due_date() {
        let db = db().await;
        let soon = ticket(&db, 3, 3600).await;
        let late = ticket(&db, 3, 5000).await;
        let none = ticket(&db, 3, 10).await;
        let st = state_sql();
        let pending = || {
            let db = db.clone();
            let st = st.clone();
            async move {
                sqlx::query_scalar::<_, i64>(&format!(
                    "SELECT t.id FROM tickets t WHERE t.status NOT IN ('resolved', 'closed') AND t.due_at IS NOT NULL
                       AND (({st}) = 'overdue' AND t.sla_breached_at IS NULL OR ({st}) = 'due_soon' AND t.sla_warned_at IS NULL)
                     ORDER BY t.id"
                ))
                .fetch_all(&db)
                .await
                .unwrap()
            }
        };
        assert_eq!(pending().await, vec![soon, late]);
        sqlx::query("UPDATE tickets SET sla_warned_at = 'x' WHERE id = ?").bind(soon).execute(&db).await.unwrap();
        sqlx::query("UPDATE tickets SET sla_breached_at = 'x', sla_warned_at = 'x' WHERE id = ?").bind(late).execute(&db).await.unwrap();
        assert!(pending().await.is_empty());
        // A new due date (later, then past again) re-arms the warnings.
        sqlx::query("UPDATE tickets SET due_by_hand = 1, due_at = '2000-01-01T00:00:00Z' WHERE id = ?").bind(late).execute(&db).await.unwrap();
        assert_eq!(pending().await, vec![late]);
        let _ = none;
    }

    #[test]
    fn parses_and_describes_due_dates() {
        assert_eq!(parse_due("2026-12-31T18:00:00+01:00").unwrap(), "2026-12-31T17:00:00Z");
        assert!(parse_due("tomorrow").is_err());
        let now = DateTime::parse_from_rfc3339("2026-12-05T12:00:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(relative("2026-12-05T12:45:00Z", now), "in 45 min");
        assert_eq!(relative("2026-12-05T09:00:00Z", now), "3 h ago");
        assert_eq!(relative("2026-12-10T12:00:00Z", now), "in 5 days");
    }
}
