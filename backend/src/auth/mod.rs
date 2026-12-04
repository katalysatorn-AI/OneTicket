//! Authentication.
//!
//! Auth is split so new identity providers can be added without touching the
//! rest of the app:
//!
//! * `session` is provider-agnostic. Every provider finishes by calling
//!   `session::start(...)` for a user row, which sets the session cookie.
//!   Handlers only ever see `CurrentUser`.
//! * `local` is the username + argon2 password provider.
//! * An OIDC provider (e.g. PocketID) will live in `oidc.rs`: a
//!   `/api/auth/oidc/login` redirect and `/api/auth/oidc/callback` that looks
//!   up or creates a user by (`auth_provider`, `external_subject`) and then
//!   calls `session::start`. It then gets listed in `providers()`.

pub mod local;
pub mod password;
pub mod session;

use axum::{
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;

pub use session::CurrentUser;

use crate::AppState;

#[derive(Serialize)]
pub struct ProviderInfo {
    pub id: &'static str,
    pub name: &'static str,
    /// "password" renders a username/password form; "redirect" a button.
    pub kind: &'static str,
}

/// Which login methods the frontend should offer.
async fn providers() -> Json<Vec<ProviderInfo>> {
    Json(vec![ProviderInfo { id: "local", name: "Username & password", kind: "password" }])
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers", get(providers))
        .route("/me", get(session::me))
        .route("/logout", post(session::logout))
        .route("/local/login", post(local::login))
}
