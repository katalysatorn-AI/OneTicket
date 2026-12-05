//! Ticket history (audit log). Triggers record every change to a ticket in
//! `ticket_events` (migration 0028); this module tells them who is acting,
//! and serves a ticket's history.
//!
//! A write transaction that changes tickets calls `set` first and `clear`
//! before committing. SQLite runs one write transaction at a time, and the
//! context row is written inside it, so other transactions never see it.
//! Changes made without a context are recorded with no actor (OneTicket).

use axum::{
    extract::{Path, State},
    Json,
};
use serde::Serialize;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    AppState,
};

/// Who is changing tickets.
pub enum Actor<'a> {
    /// A signed-in user.
    User(i64),
    /// OneTicket itself, e.g. `Webhook "Pangolin"`, `URL check "Plex"`,
    /// `Auto-close`. Recorded as the system user with this label.
    System(&'a str),
}

pub async fn set(tx: &mut sqlx::SqliteConnection, actor: Actor<'_>) -> AppResult<()> {
    match actor {
        Actor::User(id) => {
            sqlx::query("UPDATE audit_context SET actor_id = ?, label = NULL WHERE id = 1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        Actor::System(label) => {
            sqlx::query(&format!(
                "UPDATE audit_context SET actor_id = ({}), label = ? WHERE id = 1",
                crate::users::SYSTEM_USER_SQL
            ))
            .bind(label)
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(())
}

/// Sets only the label, keeping the actor (e.g. "Resolve rules" on top of
/// the user whose change set them off). Returns the label it replaced, for
/// `restore_label`.
pub async fn push_label(tx: &mut sqlx::SqliteConnection, label: &str) -> AppResult<Option<String>> {
    let old: Option<String> =
        sqlx::query_scalar("SELECT label FROM audit_context WHERE id = 1").fetch_one(&mut *tx).await?;
    sqlx::query("UPDATE audit_context SET label = ? WHERE id = 1").bind(label).execute(&mut *tx).await?;
    Ok(old)
}

pub async fn restore_label(tx: &mut sqlx::SqliteConnection, old: Option<String>) -> AppResult<()> {
    sqlx::query("UPDATE audit_context SET label = ? WHERE id = 1").bind(old).execute(&mut *tx).await?;
    Ok(())
}

/// Call before committing, so nothing after this transaction is recorded
/// in its actor's name.
pub async fn clear(tx: &mut sqlx::SqliteConnection) -> AppResult<()> {
    sqlx::query("UPDATE audit_context SET actor_id = NULL, label = NULL WHERE id = 1").execute(&mut *tx).await?;
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Event {
    pub id: i64,
    pub field: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    /// The user, if a person did it (None for OneTicket or a deleted user).
    pub actor: Option<String>,
    /// How: e.g. `Webhook "Pangolin"`, `Resolve rules`, `Health check`.
    pub via: Option<String>,
    pub created_at: String,
}

/// GET /api/cis/{id}/history: every change to a CI, newest first.
pub async fn ci_history(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<Event>>> {
    let id = crate::cis::parse_id(&id).ok_or(AppError::NotFound)?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM cis WHERE id = ?)").bind(id).fetch_one(&state.db).await?;
    if !exists {
        return Err(AppError::NotFound);
    }
    let events = sqlx::query_as(
        "SELECT e.id, e.field, e.old_value, e.new_value,
                CASE WHEN u.is_system THEN NULL ELSE COALESCE(NULLIF(u.display_name, ''), u.username) END AS actor,
                e.actor_label AS via, e.created_at
         FROM ci_events e LEFT JOIN users u ON u.id = e.actor_id
         WHERE e.ci_id = ? ORDER BY e.id DESC",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(events))
}

/// GET /api/tickets/{id}/history: every change, newest first.
pub async fn history(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<Event>>> {
    let id = crate::tickets::parse_id(&id).ok_or(AppError::NotFound)?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tickets WHERE id = ?)").bind(id).fetch_one(&state.db).await?;
    if !exists {
        return Err(AppError::NotFound);
    }
    let events = sqlx::query_as(
        "SELECT e.id, e.field, e.old_value, e.new_value,
                CASE WHEN u.is_system THEN NULL ELSE COALESCE(NULLIF(u.display_name, ''), u.username) END AS actor,
                e.actor_label AS via, e.created_at
         FROM ticket_events e LEFT JOIN users u ON u.id = e.actor_id
         WHERE e.ticket_id = ? ORDER BY e.id DESC",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(events))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn events(
        db: &sqlx::SqlitePool,
        ticket: i64,
    ) -> Vec<(String, Option<String>, Option<String>, Option<i64>, Option<String>)> {
        sqlx::query_as("SELECT field, old_value, new_value, actor_id, actor_label FROM ticket_events WHERE ticket_id = ? ORDER BY id")
            .bind(ticket)
            .fetch_all(db)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn records_changes_with_who_made_them() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let ann = sqlx::query("INSERT INTO users (username, display_name) VALUES ('ann', 'Ann')")
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        let g = sqlx::query("INSERT INTO groups (name, is_assignment) VALUES ('Desk', 1)")
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        let c =
            sqlx::query("INSERT INTO contacts (name) VALUES ('Ben')").execute(&db).await.unwrap().last_insert_rowid();

        // A user's change.
        let mut tx = db.begin().await.unwrap();
        set(&mut tx, Actor::User(ann)).await.unwrap();
        let t = sqlx::query("INSERT INTO tickets (title, created_by) VALUES ('Printer', ?)")
            .bind(ann)
            .execute(&mut *tx)
            .await
            .unwrap()
            .last_insert_rowid();
        sqlx::query("UPDATE tickets SET status = 'blocked', assignment_group_id = ?, assignee_id = ?, updated_at = 'x' WHERE id = ?")
            .bind(g)
            .bind(ann)
            .bind(t)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO ticket_contacts (ticket_id, contact_id, position) VALUES (?, ?, 0)")
            .bind(t)
            .bind(c)
            .execute(&mut *tx)
            .await
            .unwrap();
        clear(&mut tx).await.unwrap();
        tx.commit().await.unwrap();

        // OneTicket's own change, with a label.
        let mut tx = db.begin().await.unwrap();
        set(&mut tx, Actor::System("Webhook \"Pangolin\"")).await.unwrap();
        sqlx::query("UPDATE tickets SET status = 'resolved' WHERE id = ?").bind(t).execute(&mut *tx).await.unwrap();
        clear(&mut tx).await.unwrap();
        tx.commit().await.unwrap();

        // No context: no actor. And a change to nothing tracked records nothing.
        sqlx::query("UPDATE tickets SET updated_at = 'y' WHERE id = ?").bind(t).execute(&db).await.unwrap();
        sqlx::query("DELETE FROM contacts WHERE id = ?").bind(c).execute(&db).await.unwrap();

        let system: i64 = sqlx::query_scalar(crate::users::SYSTEM_USER_SQL).fetch_one(&db).await.unwrap();
        let s = |v: &str| Some(v.to_string());
        assert_eq!(
            events(&db, t).await,
            vec![
                ("created".into(), None, s("Printer"), Some(ann), None),
                // One UPDATE: SQLite runs the newest trigger first.
                ("assignee".into(), None, s("Ann"), Some(ann), None),
                ("group".into(), None, s("Desk"), Some(ann), None),
                ("status".into(), s("open"), s("blocked"), Some(ann), None),
                ("contact".into(), None, s("Ben"), Some(ann), None),
                ("status".into(), s("blocked"), s("resolved"), Some(system), s("Webhook \"Pangolin\"")),
                ("contact".into(), s("a deleted contact"), None, None, None),
            ]
        );
    }

    #[tokio::test]
    async fn records_children_moves_and_emails() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let ins = |sql: &'static str| {
            let db = db.clone();
            async move { sqlx::query(sql).execute(&db).await.unwrap().last_insert_rowid() }
        };
        let p1 = ins("INSERT INTO tickets (title) VALUES ('Parent one')").await;
        let p2 = ins("INSERT INTO tickets (title) VALUES ('Parent two')").await;
        let child = sqlx::query("INSERT INTO tickets (title, parent_id) VALUES ('Kid', ?)")
            .bind(p1)
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        sqlx::query("UPDATE tickets SET parent_id = ? WHERE id = ?").bind(p2).bind(child).execute(&db).await.unwrap();

        let a = ins("INSERT INTO contacts (name) VALUES ('Ann')").await;
        let b = ins("INSERT INTO contacts (name) VALUES ('Ben')").await;
        for (c, pos) in [(a, 0), (b, 1)] {
            sqlx::query("INSERT INTO ticket_contacts (ticket_id, contact_id, position) VALUES (?, ?, ?)")
                .bind(p1)
                .bind(c)
                .bind(pos)
                .execute(&db)
                .await
                .unwrap();
        }
        // Saving the same order again records nothing; swapping records both.
        sqlx::query("UPDATE ticket_contacts SET position = position WHERE ticket_id = ?").bind(p1).execute(&db).await.unwrap();
        sqlx::query("UPDATE ticket_contacts SET position = 1 - position WHERE ticket_id = ?").bind(p1).execute(&db).await.unwrap();

        let note = sqlx::query("INSERT INTO ticket_notes (ticket_id, body, is_public, email_status, email_to) VALUES (?, 'hi', 1, 'pending', 'a@x')")
            .bind(p1)
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        sqlx::query("UPDATE ticket_notes SET email_status = 'failed', email_error = 'timeout' WHERE id = ?")
            .bind(note)
            .execute(&db)
            .await
            .unwrap();

        let fields = |evs: Vec<(String, Option<String>, Option<String>, Option<i64>, Option<String>)>| {
            evs.into_iter().filter(|e| e.0 != "created").map(|e| (e.0, e.1, e.2)).collect::<Vec<_>>()
        };
        let s = |v: &str| Some(v.to_string());
        let kid = format!("TICK{child:05} Kid");
        assert_eq!(fields(events(&db, p2).await), vec![("child".into(), None, s(&kid))]);
        assert_eq!(
            fields(events(&db, p1).await),
            vec![
                ("child".into(), None, s(&kid)),
                ("child".into(), s(&kid), None),
                ("contact".into(), None, s("Ann")),
                ("contact".into(), None, s("Ben")),
                ("contact_moved".into(), s("Ann"), s("2")),
                ("contact_moved".into(), s("Ben"), s("1")),
                ("note".into(), None, s("public")),
                ("email_failed".into(), None, s("a@x: timeout")),
            ]
        );
    }

    #[tokio::test]
    async fn records_ci_changes() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let ann = sqlx::query("INSERT INTO users (username) VALUES ('ann')").execute(&db).await.unwrap().last_insert_rowid();
        let mut tx = db.begin().await.unwrap();
        set(&mut tx, Actor::User(ann)).await.unwrap();
        let up = sqlx::query("INSERT INTO cis (name) VALUES ('Rack')").execute(&mut *tx).await.unwrap().last_insert_rowid();
        let ci = sqlx::query("INSERT INTO cis (name, parent_id) VALUES ('Plex', ?)")
            .bind(up)
            .execute(&mut *tx)
            .await
            .unwrap()
            .last_insert_rowid();
        for sql in [
            "UPDATE cis SET name = 'Plex server', status = 'retired' WHERE id = ?1",
            "INSERT INTO ci_attributes (ci_id, key, value, position) VALUES (?1, 'ip', '10.0.0.5', 0)",
            "UPDATE ci_attributes SET value = '10.0.0.6' WHERE ci_id = ?1",
            "UPDATE cis SET parent_id = NULL WHERE id = ?1",
        ] {
            sqlx::query(sql).bind(ci).execute(&mut *tx).await.unwrap();
        }
        let t = sqlx::query("INSERT INTO tickets (title) VALUES ('Down')").execute(&mut *tx).await.unwrap().last_insert_rowid();
        sqlx::query("INSERT INTO ticket_cis (ticket_id, ci_id, position) VALUES (?, ?, 0)")
            .bind(t)
            .bind(ci)
            .execute(&mut *tx)
            .await
            .unwrap();
        clear(&mut tx).await.unwrap();
        tx.commit().await.unwrap();
        // A system note (the old status log) is not recorded; a note is.
        sqlx::query("INSERT INTO ci_notes (ci_id, author_id, body, is_system) VALUES (?, ?, 'x', 1), (?, ?, 'y', 0)")
            .bind(ci)
            .bind(ann)
            .bind(ci)
            .bind(ann)
            .execute(&db)
            .await
            .unwrap();

        let rows = |id: i64| {
            let db = db.clone();
            async move {
                sqlx::query_as::<_, (String, Option<String>, Option<String>, Option<i64>)>(
                    "SELECT field, old_value, new_value, actor_id FROM ci_events WHERE ci_id = ? ORDER BY id",
                )
                .bind(id)
                .fetch_all(&db)
                .await
                .unwrap()
            }
        };
        let s = |v: &str| Some(v.to_string());
        let a = Some(ann);
        let plex = format!("CI{ci:05} Plex server");
        let ticket = format!("TICK{t:05} Down");
        let rack = format!("CI{up:05} Rack");
        assert_eq!(
            rows(ci).await,
            vec![
                ("created".into(), None, s("Plex"), a),
                // One UPDATE: SQLite runs the newest trigger first.
                ("status".into(), s("active"), s("retired"), a),
                ("name".into(), s("Plex"), s("Plex server"), a),
                ("attribute".into(), None, s("ip: 10.0.0.5"), a),
                ("attribute".into(), s("ip: 10.0.0.5"), s("ip: 10.0.0.6"), a),
                ("parent".into(), s(&rack), None, a),
                ("ticket".into(), None, s(&ticket), a),
                ("note".into(), None, s("internal"), a),
            ]
        );
        assert_eq!(
            rows(up).await,
            vec![
                ("created".into(), None, s("Rack"), a),
                ("child".into(), None, s(&format!("CI{ci:05} Plex")), a),
                ("child".into(), s(&plex), None, a),
            ]
        );
    }
}
