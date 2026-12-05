//! Watchers and @mentions (migration 0042).
//!
//! Anyone can **watch** a ticket: they then get its notifications (notes and
//! status changes) like its creator and assignee do. Mentioning someone in a
//! note (`@blair`) notifies them with a *mention*, once, instead of the
//! ordinary note notification.

use axum::{
    extract::{Path, State},
    routing::get,
    Json, Router,
};
use serde::Serialize;

use crate::{auth::CurrentUser, error::AppResult, notes, AppState};

/// The usernames mentioned in a note: `@name` at the start or after a
/// character that isn't part of a word (so emails don't count), lowercase,
/// each once, in order.
pub fn mentioned(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let chars: Vec<char> = body.chars().collect();
    let word = |c: char| c.is_alphanumeric() || "._-".contains(c);
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' && (i == 0 || !(word(chars[i - 1]) || chars[i - 1] == '@')) {
            let name: String = chars[i + 1..].iter().take_while(|c| word(**c)).collect();
            // A trailing dot ends a sentence, not a username.
            let name = name.trim_end_matches(['.', '-']).to_lowercase();
            if !name.is_empty() && !out.contains(&name) {
                out.push(name.clone());
            }
            i += 1 + name.len();
        } else {
            i += 1;
        }
    }
    out
}

/// The ids of active people mentioned in `body`.
pub async fn mentioned_users(db: &sqlx::SqlitePool, body: &str) -> AppResult<Vec<i64>> {
    let names = mentioned(body);
    if names.is_empty() {
        return Ok(vec![]);
    }
    Ok(sqlx::query_scalar(
        "SELECT id FROM users WHERE lower(username) IN (SELECT value FROM json_each(?))
           AND is_active AND NOT is_system",
    )
    .bind(serde_json::to_string(&names).unwrap_or_default())
    .fetch_all(db)
    .await?)
}

/// After a note: a mention for each person named in it, and the ordinary
/// note notification for the other followers.
pub fn notify_note(state: &AppState, ticket: i64, me: &crate::users::User, body: &str, mentions: Vec<i64>) {
    use crate::notifications::{notify, snippet, Kind, Who};
    for u in &mentions {
        notify(state, Who::User(*u), ticket, Kind::Mention, me, snippet(body));
    }
    notify(state, Who::FollowersExcept(mentions), ticket, Kind::Note, me, snippet(body));
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Watcher {
    pub id: i64,
    pub username: String,
    pub name: String,
}

async fn list_for(db: &sqlx::SqlitePool, ticket: i64) -> AppResult<Vec<Watcher>> {
    Ok(sqlx::query_as(
        "SELECT u.id, u.username, COALESCE(NULLIF(u.display_name, ''), u.username) AS name
         FROM ticket_watchers w JOIN users u ON u.id = w.user_id WHERE w.ticket_id = ? ORDER BY name COLLATE NOCASE",
    )
    .bind(ticket)
    .fetch_all(db)
    .await?)
}

/// GET /api/tickets/{id}/watchers
async fn list(State(state): State<AppState>, _u: CurrentUser, Path(id): Path<String>) -> AppResult<Json<Vec<Watcher>>> {
    let ticket = notes::ticket_id(&state, &id).await?;
    Ok(Json(list_for(&state.db, ticket).await?))
}

/// PUT /api/tickets/{id}/watch: start watching.
async fn watch(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<String>) -> AppResult<Json<Vec<Watcher>>> {
    let ticket = notes::ticket_id(&state, &id).await?;
    sqlx::query("INSERT OR IGNORE INTO ticket_watchers (ticket_id, user_id) VALUES (?, ?)").bind(ticket).bind(me.id).execute(&state.db).await?;
    Ok(Json(list_for(&state.db, ticket).await?))
}

/// DELETE /api/tickets/{id}/watch: stop watching.
async fn unwatch(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<String>) -> AppResult<Json<Vec<Watcher>>> {
    let ticket = notes::ticket_id(&state, &id).await?;
    sqlx::query("DELETE FROM ticket_watchers WHERE ticket_id = ? AND user_id = ?").bind(ticket).bind(me.id).execute(&state.db).await?;
    Ok(Json(list_for(&state.db, ticket).await?))
}

/// For tickets.rs: `/api/tickets/{id}/watchers` and `/watch`.
pub fn routes(r: Router<AppState>) -> Router<AppState> {
    r.route("/{id}/watchers", get(list)).route("/{id}/watch", axum::routing::put(watch).delete(unwatch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_mentions() {
        assert_eq!(mentioned("@blair can you look? cc @Sam.Lee."), vec!["blair", "sam.lee"]);
        assert_eq!(mentioned("mail me at sam@example.com"), Vec::<String>::new());
        assert_eq!(mentioned("(@alex) and @alex again, @@x"), vec!["alex"]);
        assert_eq!(mentioned("no mentions @ all"), Vec::<String>::new());
        assert_eq!(mentioned("@jo-anne, @ü_ber"), vec!["jo-anne", "ü_ber"]);
    }

    #[tokio::test]
    async fn resolves_people_only() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let blair = sqlx::query("INSERT INTO users (username) VALUES ('Blair')").execute(&db).await.unwrap().last_insert_rowid();
        sqlx::query("INSERT INTO users (username, is_active) VALUES ('gone', 0)").execute(&db).await.unwrap();
        assert_eq!(mentioned_users(&db, "@blair @gone @nobody").await.unwrap(), vec![blair]);
    }
}
