use std::sync::OnceLock;

use axum::{extract::State, Json};
use axum_extra::extract::CookieJar;
use serde::Deserialize;

use super::{password, session};
use crate::{
    error::{AppError, AppResult},
    users::User,
    AppState,
};

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

/// Used when the username doesn't exist so the response time doesn't reveal
/// whether an account exists.
fn dummy_hash() -> &'static str {
    static H: OnceLock<String> = OnceLock::new();
    H.get_or_init(|| password::hash("not-a-real-password").expect("dummy hash"))
}

pub async fn login(
    State(state): State<AppState>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: axum::http::HeaderMap,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> AppResult<(CookieJar, Json<User>)> {
    let address = super::ratelimit::client_address(&headers, Some(peer));
    if let Some(wait) = state.login_limiter.blocked(&req.username, &address) {
        let minutes = wait.as_secs().div_ceil(60).max(1);
        return Err(AppError::TooManyRequests(format!(
            "too many failed sign-ins; try again in {minutes} minute{}",
            if minutes == 1 { "" } else { "s" }
        )));
    }
    let row: Option<(i64, Option<String>)> = sqlx::query_as(
        "SELECT id, password_hash FROM users WHERE username = ? AND password_hash IS NOT NULL AND is_active = 1",
    )
    .bind(req.username.trim())
    .fetch_optional(&state.db)
    .await?;

    let (user_id, phc) = match row {
        Some((id, Some(phc))) => (Some(id), phc),
        _ => (None, dummy_hash().to_string()),
    };
    let pw = req.password.clone();
    let ok = tokio::task::spawn_blocking(move || password::verify(&pw, &phc))
        .await
        .map_err(|e| AppError::Internal(e.into()))?;

    match (user_id, ok) {
        (Some(id), true) => {
            state.login_limiter.succeeded(&req.username);
            let user = User::by_id(&state.db, id).await?.ok_or(AppError::Unauthorized)?;
            let jar = session::start(&state, jar, id).await?;
            Ok((jar, Json(user)))
        }
        _ => {
            state.login_limiter.failed(&req.username, &address);
            Err(AppError::BadRequest("invalid username or password".into()))
        }
    }
}
