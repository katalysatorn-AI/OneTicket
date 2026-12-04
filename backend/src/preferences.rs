//! Per-user preferences: a small key/value store where each value is any
//! JSON document. The server doesn't interpret the values; the frontend
//! decides what keys exist (e.g. `theme`, `ticketList.filters`) and what
//! their defaults are, so adding a preference needs no backend change.
//! Users can only read and write their own preferences.

use axum::{extract::State, routing::get, Json, Router};
use serde_json::{Map, Value};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    AppState,
};

const MAX_KEY_LEN: usize = 64;
const MAX_VALUE_BYTES: usize = 8 * 1024;
const MAX_KEYS: i64 = 100;

/// Keys are short identifiers such as `theme` or `ticketList.filters`.
fn valid_key(k: &str) -> bool {
    !k.is_empty()
        && k.len() <= MAX_KEY_LEN
        && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

async fn load(state: &AppState, user_id: i64) -> AppResult<Map<String, Value>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT key, value FROM user_preferences WHERE user_id = ? ORDER BY key")
            .bind(user_id)
            .fetch_all(&state.db)
            .await?;
    // A value that somehow isn't valid JSON is skipped rather than failing
    // the whole request; the client then falls back to its default.
    Ok(rows
        .into_iter()
        .filter_map(|(k, v)| serde_json::from_str(&v).ok().map(|v| (k, v)))
        .collect())
}

/// All of the signed-in user's preferences as one object, `{key: value}`.
/// Keys that were never set are absent.
async fn get_all(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Map<String, Value>>> {
    Ok(Json(load(&state, me.id).await?))
}

/// Merges `{key: value}` into the user's preferences. A `null` value removes
/// the key (back to the client's default). Returns the full set afterwards.
async fn patch(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(changes): Json<Map<String, Value>>,
) -> AppResult<Json<Map<String, Value>>> {
    for (k, v) in &changes {
        if !valid_key(k) {
            return Err(AppError::BadRequest(format!(
                "invalid preference key {k:?}: use up to {MAX_KEY_LEN} letters, digits, '.', '_' or '-'"
            )));
        }
        if v.to_string().len() > MAX_VALUE_BYTES {
            return Err(AppError::BadRequest(format!("preference {k:?} is too large")));
        }
    }

    let mut tx = state.db.begin().await?;
    for (k, v) in &changes {
        if v.is_null() {
            sqlx::query("DELETE FROM user_preferences WHERE user_id = ? AND key = ?")
                .bind(me.id)
                .bind(k)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query(
                "INSERT INTO user_preferences (user_id, key, value) VALUES (?, ?, ?)
                 ON CONFLICT (user_id, key) DO UPDATE
                 SET value = excluded.value, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
            )
            .bind(me.id)
            .bind(k)
            .bind(v.to_string())
            .execute(&mut *tx)
            .await?;
        }
    }
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM user_preferences WHERE user_id = ?")
        .bind(me.id)
        .fetch_one(&mut *tx)
        .await?;
    if count > MAX_KEYS {
        // Dropping the transaction rolls the changes back.
        return Err(AppError::BadRequest(format!("too many preferences (at most {MAX_KEYS})")));
    }
    tx.commit().await?;

    Ok(Json(load(&state, me.id).await?))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_all).patch(patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_keys() {
        assert!(valid_key("theme"));
        assert!(valid_key("ticketList.filters"));
        assert!(valid_key("a_b-c.1"));
        assert!(!valid_key(""));
        assert!(!valid_key("has space"));
        assert!(!valid_key("slash/key"));
        assert!(!valid_key(&"x".repeat(MAX_KEY_LEN + 1)));
    }
}
