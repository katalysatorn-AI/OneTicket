use argon2::password_hash::rand_core::{OsRng, RngCore};
use axum::{
    extract::{FromRequestParts, State},
    http::request::Parts,
    Json,
};
use axum_extra::extract::{
    cookie::{Cookie, SameSite},
    CookieJar,
};

use crate::{
    error::{AppError, AppResult},
    users::User,
    AppState,
};

pub const COOKIE_NAME: &str = "oneticket_session";
/// The service portal's own session, so signing in or out of one doesn't
/// touch the other.
pub const PORTAL_COOKIE_NAME: &str = "oneticket_portal_session";

fn cookie_name(state: &AppState) -> &'static str {
    if state.portal { PORTAL_COOKIE_NAME } else { COOKIE_NAME }
}

/// Hex string from `n` random bytes.
pub fn random_token(n: usize) -> String {
    let mut bytes = vec![0u8; n];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What the database keeps of a session token: its SHA-256, so a copy of
/// the database can't be used to sign in.
pub fn token_hash(token: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Create a session for `user_id` and attach the cookie. Called by every auth
/// provider once it has established who the user is.
pub async fn start(state: &AppState, jar: CookieJar, user_id: i64) -> AppResult<CookieJar> {
    let token = random_token(32);
    // Expired sessions are of no use; clear them out now and then.
    sqlx::query("DELETE FROM sessions WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%SZ', 'now')")
        .execute(&state.db)
        .await?;
    sqlx::query(
        "INSERT INTO sessions (token, user_id, expires_at)
         VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?))",
    )
    .bind(token_hash(&token))
    .bind(user_id)
    .bind(format!("+{} days", state.config.session_days))
    .execute(&state.db)
    .await?;

    let cookie = Cookie::build((cookie_name(state), token))
        .path("/")
        .http_only(true)
        .secure(state.config.cookie_secure)
        .same_site(SameSite::Lax)
        .max_age(time_days(state.config.session_days))
        .build();
    Ok(jar.add(cookie))
}

fn time_days(days: i64) -> time::Duration {
    time::Duration::days(days)
}

/// The logged-in user. Add it as a handler argument to require auth.
pub struct CurrentUser(pub User);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        // An API token (tokens.rs) instead of a session; not on the portal.
        if !state.portal {
            if let Some(token) = crate::tokens::bearer(&parts.headers) {
                let user_id = crate::tokens::authenticate(&state.db, token).await?;
                let user = User::by_id(&state.db, user_id).await?.ok_or(AppError::Unauthorized)?;
                return Ok(CurrentUser(user));
            }
        }
        let jar = CookieJar::from_headers(&parts.headers);
        let token = token_hash(jar.get(cookie_name(state)).ok_or(AppError::Unauthorized)?.value());
        let user_id: Option<i64> = sqlx::query_scalar(
            "SELECT s.user_id FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token = ? AND u.is_active = 1 AND s.expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
        )
        .bind(&token)
        .fetch_optional(&state.db)
        .await?;
        let user_id = user_id.ok_or(AppError::Unauthorized)?;
        let user = User::by_id(&state.db, user_id).await?.ok_or(AppError::Unauthorized)?;
        Ok(CurrentUser(user))
    }
}

pub async fn me(CurrentUser(user): CurrentUser) -> Json<User> {
    Json(user)
}

pub async fn logout(State(state): State<AppState>, jar: CookieJar) -> AppResult<CookieJar> {
    let name = cookie_name(&state);
    if let Some(c) = jar.get(name) {
        sqlx::query("DELETE FROM sessions WHERE token = ?").bind(token_hash(c.value())).execute(&state.db).await?;
    }
    Ok(jar.remove(Cookie::build(name).path("/")))
}
