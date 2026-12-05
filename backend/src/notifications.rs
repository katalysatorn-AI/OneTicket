//! In-app notifications: the bell in the top bar. A user is notified when
//! someone else
//!
//! - assigns a ticket to them (`assigned`),
//! - assigns a ticket to one of their groups, with no assignee
//!   (`assigned_group`),
//! - adds a note to a ticket they are assigned to or opened (`note`),
//! - changes the status of a ticket they are assigned to or opened
//!   (`status`).
//!
//! Nobody is notified about their own changes, and deactivated users get
//! nothing. Notifications are written after the change is committed and
//! never fail it: problems are only logged. Each user keeps their latest
//! `KEEP`. A new notification is pushed to the user's open tabs as a
//! `notifications` live event (see `live`), which carries no content.

use axum::{
    extract::{Query, State},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    tickets::{format_id, parse_id},
    users::User,
    AppState,
};

/// Notifications kept per user; older ones are dropped.
const KEEP: i64 = 200;

#[derive(Clone, Copy)]
pub enum Kind {
    Assigned,
    AssignedGroup,
    Note,
    Status,
    /// A ticket's due date is close (sla.rs).
    SlaWarning,
    /// A ticket is past its due date.
    SlaBreached,
    /// Mentioned in a note (watchers.rs).
    Mention,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Assigned => "assigned",
            Kind::AssignedGroup => "assigned_group",
            Kind::Note => "note",
            Kind::Status => "status",
            Kind::SlaWarning => "sla_warning",
            Kind::SlaBreached => "sla_breached",
            Kind::Mention => "mention",
        }
    }
}

/// Who a notification goes to.
pub enum Who {
    User(i64),
    /// The members of a group.
    Group(i64),
    /// The members of a group, keeping the detail as given.
    GroupMembers(i64),
    /// Whoever opened the ticket, its assignee and its watchers.
    Followers,
    /// The followers, except these users (e.g. mentioned in the note, so
    /// they get a mention instead).
    FollowersExcept(Vec<i64>),
}

/// Notifies `who` (except `actor`, and anyone deactivated) about ticket
/// `ticket_id`, in the background. For `Who::Group` the detail is the
/// group's name.
pub fn notify(state: &AppState, who: Who, ticket_id: i64, kind: Kind, actor: &User, detail: String) {
    notify_as(state, who, ticket_id, kind, actor.id, detail)
}

/// `notify`, by user id: for OneTicket's own system user, which isn't a
/// `User` (sla.rs).
pub fn notify_as(state: &AppState, who: Who, ticket_id: i64, kind: Kind, actor: i64, detail: String) {
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = write(&state, who, ticket_id, kind, actor, detail).await {
            tracing::warn!("couldn't write notifications for {}: {e}", format_id(ticket_id));
        }
    });
}

async fn write(
    state: &AppState,
    who: Who,
    ticket_id: i64,
    kind: Kind,
    actor: i64,
    mut detail: String,
) -> anyhow::Result<()> {
    let db = &state.db;
    let mut users = match &who {
        Who::User(u) => vec![*u],
        Who::Group(g) => {
            detail = sqlx::query_scalar("SELECT name FROM groups WHERE id = ?").bind(g).fetch_one(db).await?;
            sqlx::query_scalar("SELECT user_id FROM group_members WHERE group_id = ?").bind(g).fetch_all(db).await?
        }
        Who::GroupMembers(g) => {
            sqlx::query_scalar("SELECT user_id FROM group_members WHERE group_id = ?").bind(g).fetch_all(db).await?
        }
        Who::Followers | Who::FollowersExcept(_) => {
            let (by, assignee): (i64, Option<i64>) =
                sqlx::query_as("SELECT created_by, assignee_id FROM tickets WHERE id = ?")
                    .bind(ticket_id)
                    .fetch_one(db)
                    .await?;
            let watchers: Vec<i64> =
                sqlx::query_scalar("SELECT user_id FROM ticket_watchers WHERE ticket_id = ?").bind(ticket_id).fetch_all(db).await?;
            let except = if let Who::FollowersExcept(e) = &who { e.clone() } else { vec![] };
            std::iter::once(by).chain(assignee).chain(watchers).filter(|u| !except.contains(u)).collect()
        }
    };
    users.sort_unstable();
    users.dedup();
    users.retain(|u| *u != actor);
    let mut notified = Vec::new();
    let mut tx = state.db.begin().await?;
    for user in users {
        let done = sqlx::query(
            "INSERT INTO notifications (user_id, ticket_id, kind, actor_id, detail)
             SELECT id, ?, ?, ?, ? FROM users WHERE id = ? AND is_active AND NOT is_system",
        )
        .bind(ticket_id)
        .bind(kind.as_str())
        .bind(actor)
        .bind(&detail)
        .bind(user)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() > 0 {
            sqlx::query(
                "DELETE FROM notifications WHERE user_id = ?1 AND id NOT IN
                   (SELECT id FROM notifications WHERE user_id = ?1 ORDER BY id DESC LIMIT ?2)",
            )
            .bind(user)
            .bind(KEEP)
            .execute(&mut *tx)
            .await?;
            notified.push(user);
        }
    }
    tx.commit().await?;
    for user in notified {
        state.live.notifications_changed(user);
    }
    Ok(())
}

/// The start of a note, for the list: its first line, shortened.
pub fn snippet(body: &str) -> String {
    let line = body.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut out: String = line.chars().take(100).collect();
    if line.chars().count() > 100 {
        out.push('…');
    }
    out
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Notification {
    pub id: i64,
    #[sqlx(skip)]
    pub ticket: String,
    #[serde(skip)]
    pub ticket_id: i64,
    pub ticket_title: String,
    pub kind: String,
    /// Who did it (None: a deleted user).
    pub actor: Option<String>,
    pub detail: String,
    pub created_at: String,
    pub read: bool,
}

#[derive(Serialize)]
pub struct List {
    pub unread: i64,
    pub notifications: Vec<Notification>,
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub unread: bool,
    pub limit: Option<i64>,
}

async fn unread_count(db: &sqlx::SqlitePool, user: i64) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE user_id = ? AND read_at IS NULL")
        .bind(user)
        .fetch_one(db)
        .await
}

/// GET /api/notifications?unread=true&limit=N: your latest notifications
/// (default 30, at most 200), newest first, with the unread count.
async fn list(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<List>> {
    let limit = q.limit.unwrap_or(30).clamp(1, KEEP);
    let mut rows: Vec<Notification> = sqlx::query_as(
        "SELECT n.id, n.ticket_id, t.title AS ticket_title, n.kind,
                COALESCE(NULLIF(u.display_name, ''), u.username) AS actor, n.detail, n.created_at,
                n.read_at IS NOT NULL AS read
         FROM notifications n
         JOIN tickets t ON t.id = n.ticket_id
         LEFT JOIN users u ON u.id = n.actor_id
         WHERE n.user_id = ? AND (? = 0 OR n.read_at IS NULL)
         ORDER BY n.id DESC LIMIT ?",
    )
    .bind(me.id)
    .bind(q.unread)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;
    for n in &mut rows {
        n.ticket = format_id(n.ticket_id);
    }
    Ok(Json(List { unread: unread_count(&state.db, me.id).await?, notifications: rows }))
}

#[derive(Deserialize)]
pub struct MarkRead {
    /// These notifications.
    #[serde(default)]
    pub ids: Vec<i64>,
    /// Every notification about this ticket (e.g. on opening it).
    pub ticket: Option<String>,
    /// All of them.
    #[serde(default)]
    pub all: bool,
}

#[derive(Serialize)]
pub struct Unread {
    pub unread: i64,
}

/// POST /api/notifications/read: mark your notifications read, by `ids`,
/// by `ticket` or `all`. Returns the unread count.
async fn mark_read(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<MarkRead>,
) -> AppResult<Json<Unread>> {
    const SET: &str = "UPDATE notifications SET read_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                       WHERE user_id = ? AND read_at IS NULL";
    let mut changed = 0;
    if req.all {
        changed += sqlx::query(SET).bind(me.id).execute(&state.db).await?.rows_affected();
    }
    if let Some(t) = &req.ticket {
        let tid = parse_id(t).ok_or_else(|| AppError::BadRequest(format!("{t} isn't a ticket ID")))?;
        changed += sqlx::query(&format!("{SET} AND ticket_id = ?"))
            .bind(me.id)
            .bind(tid)
            .execute(&state.db)
            .await?
            .rows_affected();
    }
    for id in &req.ids {
        changed +=
            sqlx::query(&format!("{SET} AND id = ?")).bind(me.id).bind(id).execute(&state.db).await?.rows_affected();
    }
    if changed > 0 {
        // Other tabs update their bell.
        state.live.notifications_changed(me.id);
    }
    Ok(Json(Unread { unread: unread_count(&state.db, me.id).await? }))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(list)).route("/read", post(mark_read))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_take_the_first_line() {
        assert_eq!(snippet("\n  Rebooted the NAS.  \nMore detail"), "Rebooted the NAS.");
        assert_eq!(snippet(""), "");
        let long = "x".repeat(150);
        assert_eq!(snippet(&long).chars().count(), 101);
    }
}
