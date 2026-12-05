//! Authentication.
//!
//! Auth is split so new identity providers can be added without touching the
//! rest of the app:
//!
//! * `session` is provider-agnostic. Every provider finishes by calling
//!   `session::start(...)` for a user row, which sets the session cookie.
//!   Handlers only ever see `CurrentUser`.
//! * `local` is the username + argon2 password provider.
//! * `oidc.rs` is OpenID Connect (e.g. PocketID). Providers are configured
//!   in the database from Settings, and each one is listed in `providers()`.

pub mod local;
pub mod ratelimit;
pub mod oidc;
pub mod password;
pub mod session;

use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;

pub use session::CurrentUser;

use crate::AppState;

#[derive(Serialize)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    /// "password" renders a username/password form; "redirect" a button.
    pub kind: &'static str,
    pub login_url: Option<String>,
}

/// Which login methods the frontend should offer.
async fn providers(State(state): State<AppState>) -> crate::error::AppResult<Json<Vec<ProviderInfo>>> {
    let mut out = vec![ProviderInfo {
        id: "local".into(),
        name: "Username & password".into(),
        kind: "password",
        login_url: None,
    }];
    for p in oidc::enabled_providers(&state.db).await? {
        out.push(ProviderInfo {
            login_url: Some(format!("/api/auth/oidc/{}/login", p.slug)),
            id: p.slug,
            name: p.name,
            kind: "redirect",
        });
    }
    Ok(Json(out))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers", get(providers))
        .route("/me", get(session::me))
        .route("/logout", post(session::logout))
        .route("/local/login", post(local::login))
        .nest("/oidc", oidc::router())
}
