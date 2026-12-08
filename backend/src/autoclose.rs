//! Closing tickets. Nobody closes a ticket by hand: a resolved ticket closes
//! by itself `close_after_days` after it was resolved (set by admins in
//! Settings), unless it's reopened first. A closed ticket is read-only (see
//! `tickets::ensure_not_closed`); if the problem comes back, it gets a new
//! ticket.

use std::time::Duration;

use axum::{extract::State, routing::get, Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::require_admin,
    AppState,
};

pub const MIN_DAYS: i64 = 1;
pub const MAX_DAYS: i64 = 365;
/// How often resolved tickets are checked.
const EVERY: Duration = Duration::from_secs(10 * 60);

#[derive(Serialize, sqlx::FromRow)]
pub struct TicketSettings {
    /// Days after being resolved that a ticket closes by itself.
    pub close_after_days: i64,
    /// The group new tickets get when none is chosen (see
    /// `tickets::default_group`). Not in this module's sense of closing, but
    /// stored with the other ticket settings.
    pub default_assignment_group_id: Option<i64>,
    /// The largest file attachment, in MB (attachments.rs).
    pub attachment_max_mb: i64,
    /// Email contacts a satisfaction survey when a ticket is resolved
    /// (satisfaction.rs).
    pub survey_enabled: bool,
}

/// PUT body: each field is optional, so a client can change one setting
/// without knowing the others. `default_assignment_group_id: null` clears it.
#[derive(Deserialize)]
pub struct UpdateSettings {
    pub close_after_days: Option<i64>,
    #[serde(default, deserialize_with = "crate::tickets::double_option")]
    pub default_assignment_group_id: Option<Option<i64>>,
    pub attachment_max_mb: Option<i64>,
    pub survey_enabled: Option<bool>,
}

async fn load(db: &SqlitePool) -> AppResult<TicketSettings> {
    Ok(sqlx::query_as("SELECT close_after_days, default_assignment_group_id, attachment_max_mb, survey_enabled FROM ticket_settings WHERE id = 1")
        .fetch_one(db)
        .await?)
}

/// GET /api/ticket-settings: anyone signed in (the ticket page says when a
/// resolved ticket will close).
async fn get_settings(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<TicketSettings>> {
    Ok(Json(load(&state.db).await?))
}

/// PUT /api/ticket-settings (admin). Takes effect at the next check, for
/// tickets already resolved too.
async fn put_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<UpdateSettings>,
) -> AppResult<Json<TicketSettings>> {
    require_admin(&me)?;
    if let Some(days) = req.close_after_days {
        if !(MIN_DAYS..=MAX_DAYS).contains(&days) {
            return Err(AppError::BadRequest(format!("days must be between {MIN_DAYS} and {MAX_DAYS}")));
        }
    }
    if let Some(mb) = req.attachment_max_mb {
        if !(1..=crate::attachments::HARD_MAX_MB).contains(&mb) {
            return Err(AppError::BadRequest(format!("attachment_max_mb must be 1 to {}", crate::attachments::HARD_MAX_MB)));
        }
    }
    if let Some(Some(g)) = req.default_assignment_group_id {
        // Must be an assignment group, as for any ticket.
        crate::tickets::check_assignment(&state.db, Some(g), None, None).await?;
    }
    if req.survey_enabled == Some(true) {
        // Surveys are links to the service portal, sent by email.
        if state.config.portal_public_url.is_none() {
            return Err(AppError::BadRequest(
                "set PORTAL_PUBLIC_URL (the service portal's address) so survey links point somewhere contacts can open".into(),
            ));
        }
        if !crate::smtp::load(&state.db).await?.enabled {
            return Err(AppError::BadRequest("turn on email (Settings > Email) so surveys can be sent".into()));
        }
    }
    let mut tx = state.db.begin().await?;
    if let Some(on) = req.survey_enabled {
        // Turning surveys on only asks about tickets resolved from now on;
        // turning them off and on again doesn't reach back either.
        sqlx::query(
            "UPDATE ticket_settings SET survey_since = CASE WHEN ? AND NOT survey_enabled
                 THEN strftime('%Y-%m-%dT%H:%M:%SZ', 'now') ELSE survey_since END,
             survey_enabled = ? WHERE id = 1",
        )
        .bind(on)
        .bind(on)
        .execute(&mut *tx)
        .await?;
    }
    if let Some(days) = req.close_after_days {
        sqlx::query("UPDATE ticket_settings SET close_after_days = ? WHERE id = 1").bind(days).execute(&mut *tx).await?;
    }
    if let Some(mb) = req.attachment_max_mb {
        sqlx::query("UPDATE ticket_settings SET attachment_max_mb = ? WHERE id = 1").bind(mb).execute(&mut *tx).await?;
    }
    if let Some(group) = req.default_assignment_group_id {
        sqlx::query("UPDATE ticket_settings SET default_assignment_group_id = ? WHERE id = 1")
            .bind(group)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if req.close_after_days.is_some() {
        close_due(&state).await?;
    }
    Ok(Json(load(&state.db).await?))
}

pub fn settings_router() -> Router<AppState> {
    Router::new().route("/", get(get_settings).put(put_settings))
}

/// Closes every resolved ticket whose time is up, each with a note saying
/// why. Returns how many were closed.
pub async fn close_due(state: &AppState) -> AppResult<usize> {
    let days = load(&state.db).await?.close_after_days;
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::System("Auto-close")).await?;
    let due: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM tickets WHERE status = 'resolved'
         AND resolved_at <= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || ? || ' days')",
    )
    .bind(days)
    .fetch_all(&mut *tx)
    .await?;
    let plural = if days == 1 { "day" } else { "days" };
    for &id in &due {
        sqlx::query("INSERT INTO ticket_notes (ticket_id, author_label, body) VALUES (?, 'OneTicket', ?)")
            .bind(id)
            .bind(format!(
                "Closed automatically, {days} {plural} after it was resolved. Closed tickets can't be changed: \
                 if the problem comes back, open a new ticket."
            ))
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE tickets SET status = 'closed', updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    if !due.is_empty() {
        tracing::info!("closed {} resolved ticket(s) after {days} {plural}", due.len());
        state.live.tickets_changed();
    }
    Ok(due.len())
}

/// Checks for tickets to close at start-up and then every few minutes.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(EVERY);
        loop {
            tick.tick().await;
            if let Err(e) = crate::satisfaction::send_due(&state).await {
                tracing::error!("sending satisfaction surveys failed: {e:?}");
            }
            if let Err(e) = close_due(&state).await {
                tracing::error!("closing resolved tickets failed: {e:?}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::SqlitePoolOptions;

    async fn db() -> sqlx::SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    async fn times(db: &sqlx::SqlitePool, id: i64) -> (Option<String>, Option<String>) {
        sqlx::query_as("SELECT resolved_at, closed_at FROM tickets WHERE id = ?").bind(id).fetch_one(db).await.unwrap()
    }

    #[tokio::test]
    async fn triggers_keep_resolved_and_closed_times() {
        let db = db().await;
        let id =
            sqlx::query("INSERT INTO tickets (title) VALUES ('x')").execute(&db).await.unwrap().last_insert_rowid();
        assert_eq!(times(&db, id).await, (None, None));
        let set = |s: &'static str| sqlx::query("UPDATE tickets SET status = ? WHERE id = ?").bind(s).bind(id);
        set("resolved").execute(&db).await.unwrap();
        let (resolved, closed) = times(&db, id).await;
        assert!(resolved.is_some() && closed.is_none());
        set("closed").execute(&db).await.unwrap();
        let (r2, closed) = times(&db, id).await;
        assert_eq!(r2, resolved, "closing keeps when it was resolved");
        assert!(closed.is_some());
        set("open").execute(&db).await.unwrap();
        assert_eq!(times(&db, id).await, (None, None));
    }
}
