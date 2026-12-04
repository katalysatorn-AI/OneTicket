//! Outgoing mail (SMTP). Admins configure the server in Settings; other parts
//! of the app will call `send` once there's something to email about.

use axum::{extract::State, routing::get, Json, Router};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::User,
    AppState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum TlsMode {
    /// Plain SMTP, no encryption. Only for a relay on a trusted network.
    None,
    /// Connect in plain text, then upgrade with STARTTLS (usually port 587).
    Starttls,
    /// TLS from the first byte, "SMTPS" (usually port 465).
    Tls,
}

/// The stored row. `password_enc` is sealed with `AppState::secrets`.
#[derive(sqlx::FromRow)]
pub struct SmtpSettings {
    pub enabled: bool,
    pub host: String,
    pub port: i64,
    pub tls_mode: TlsMode,
    pub username: Option<String>,
    pub password_enc: Option<String>,
    pub from_address: String,
    pub from_name: Option<String>,
    pub updated_at: String,
}

/// What the admin API returns. The password is never sent back.
#[derive(Serialize)]
pub struct SmtpView {
    pub enabled: bool,
    pub host: String,
    pub port: i64,
    pub tls_mode: TlsMode,
    pub username: Option<String>,
    pub has_password: bool,
    pub from_address: String,
    pub from_name: Option<String>,
    pub updated_at: String,
}

impl From<SmtpSettings> for SmtpView {
    fn from(s: SmtpSettings) -> Self {
        Self {
            enabled: s.enabled,
            host: s.host,
            port: s.port,
            tls_mode: s.tls_mode,
            username: s.username,
            has_password: s.password_enc.is_some(),
            from_address: s.from_address,
            from_name: s.from_name,
            updated_at: s.updated_at,
        }
    }
}

#[derive(Deserialize)]
pub struct SmtpInput {
    pub enabled: bool,
    pub host: String,
    pub port: i64,
    pub tls_mode: TlsMode,
    pub username: Option<String>,
    /// Empty or absent keeps the stored password; `clear_password` removes it.
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    pub from_address: String,
    pub from_name: Option<String>,
}

fn require_admin(me: &User) -> AppResult<()> {
    if me.is_admin {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub async fn load(db: &sqlx::SqlitePool) -> AppResult<SmtpSettings> {
    Ok(sqlx::query_as(
        "SELECT enabled, host, port, tls_mode, username, password_enc, from_address, from_name, updated_at
         FROM smtp_settings WHERE id = 1",
    )
    .fetch_one(db)
    .await?)
}

async fn get_settings(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<SmtpView>> {
    require_admin(&me)?;
    Ok(Json(load(&state.db).await?.into()))
}

async fn put_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<SmtpInput>,
) -> AppResult<Json<SmtpView>> {
    require_admin(&me)?;
    let host = req.host.trim().to_string();
    let from_address = req.from_address.trim().to_string();
    if !(1..=65535).contains(&req.port) {
        return Err(AppError::BadRequest("port must be between 1 and 65535".into()));
    }
    if req.enabled && host.is_empty() {
        return Err(AppError::BadRequest("host is required".into()));
    }
    if !from_address.is_empty() && from_address.parse::<lettre::Address>().is_err() {
        return Err(AppError::BadRequest("from address is not a valid email address".into()));
    }
    if req.enabled && from_address.is_empty() {
        return Err(AppError::BadRequest("from address is required".into()));
    }

    let current = load(&state.db).await?;
    let password_enc = if req.clear_password {
        None
    } else if let Some(p) = req.password.filter(|p| !p.is_empty()) {
        Some(state.secrets.encrypt(&p)?)
    } else {
        current.password_enc
    };

    sqlx::query(
        "UPDATE smtp_settings SET enabled = ?, host = ?, port = ?, tls_mode = ?, username = ?,
            password_enc = ?, from_address = ?, from_name = ?,
            updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = 1",
    )
    .bind(req.enabled)
    .bind(&host)
    .bind(req.port)
    .bind(req.tls_mode)
    .bind(clean(req.username))
    .bind(password_enc)
    .bind(&from_address)
    .bind(clean(req.from_name))
    .execute(&state.db)
    .await?;
    tracing::info!(admin = %me.username, "SMTP settings updated");
    Ok(Json(load(&state.db).await?.into()))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_settings).put(put_settings))
}
