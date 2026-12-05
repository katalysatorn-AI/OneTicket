//! Encryption at rest, from the app's side: whether the database is
//! encrypted, and the admin's prompt to encrypt an existing unencrypted one
//! (see db.rs for how it is done).
//!
//! "Encrypt now" can't swap the database under the running app, so it
//! records the request and restarts OneTicket (its container's restart
//! policy brings it back); on start, db.rs encrypts it before anything else
//! opens it.

use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::require_admin,
    AppState,
};

#[derive(Serialize)]
pub struct Status {
    pub encrypted: bool,
    /// An admin may encrypt it from the app (not when ENCRYPT_DATA=false).
    pub can_encrypt: bool,
    /// Ask this user now: an admin, on an unencrypted database, who hasn't
    /// chosen "Don't ask again".
    pub prompt: bool,
    /// Where the key is or will be: "DATA_KEY" or "data.key".
    pub key_source: &'static str,
}

fn can_encrypt(state: &AppState) -> bool {
    !state.encrypted && state.config.encrypt_data != Some(false)
}

/// GET /api/encryption
async fn status(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Status>> {
    let ask: String = sqlx::query_scalar("SELECT encryption_prompt FROM app_settings WHERE id = 1").fetch_one(&state.db).await?;
    Ok(Json(Status {
        encrypted: state.encrypted,
        can_encrypt: can_encrypt(&state),
        prompt: me.is_admin && can_encrypt(&state) && ask == "ask",
        key_source: if state.config.data_key.is_some() { "DATA_KEY" } else { "data.key" },
    }))
}

/// POST /api/encryption (admin): "Encrypt now". Answers 202, then restarts.
async fn encrypt(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<StatusCode> {
    require_admin(&me)?;
    if !can_encrypt(&state) {
        return Err(AppError::Conflict(if state.encrypted {
            "the database is already encrypted".into()
        } else {
            "encryption is turned off with ENCRYPT_DATA=false".into()
        }));
    }
    sqlx::query("UPDATE app_settings SET encryption_requested = 1 WHERE id = 1").execute(&state.db).await?;
    tracing::warn!("{} asked to encrypt the database; restarting to do it", me.username);
    tokio::spawn(async move {
        // Let the answer reach the browser, then close the database cleanly.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        state.db.close().await;
        std::process::exit(0);
    });
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
pub struct Prompt {
    /// "never": don't ask again; "ask": ask again.
    pub prompt: String,
}

/// PUT /api/encryption/prompt (admin)
async fn set_prompt(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<Prompt>,
) -> AppResult<StatusCode> {
    require_admin(&me)?;
    if !matches!(req.prompt.as_str(), "ask" | "never") {
        return Err(AppError::BadRequest("prompt must be ask or never".into()));
    }
    sqlx::query("UPDATE app_settings SET encryption_prompt = ? WHERE id = 1").bind(&req.prompt).execute(&state.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(status).post(encrypt)).route("/prompt", axum::routing::put(set_prompt))
}
