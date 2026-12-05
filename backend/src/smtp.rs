//! Outgoing mail (SMTP). Admins configure the server in Settings; other parts
//! of the app (such as public ticket notes) call `send`.

use std::time::Duration;

use anyhow::Context;
use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use lettre::{
    message::{header::ContentType, Attachment, Mailbox, MultiPart, SinglePart},
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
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

impl TlsMode {
    pub fn label(self) -> &'static str {
        match self {
            TlsMode::None => "no encryption",
            TlsMode::Starttls => "STARTTLS",
            TlsMode::Tls => "TLS",
        }
    }
}

/// The error and its causes, skipping causes the outer message already repeats
/// (lettre includes its source in its own message).
pub fn error_chain(e: &anyhow::Error) -> String {
    let mut out = String::new();
    for cause in e.chain() {
        let text = cause.to_string();
        if !out.contains(&text) {
            if !out.is_empty() {
                out.push_str(": ");
            }
            out.push_str(&text);
        }
    }
    out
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

/// An email to send. `body` is the plain-text version; `html`, when given,
/// is sent alongside it so mail clients can show whichever they prefer.
pub struct Email {
    /// Everyone the email goes to, all in To (they see each other).
    pub to: Vec<Mailbox>,
    pub subject: String,
    pub body: String,
    pub html: Option<String>,
    /// Images the HTML refers to as `cid:<content_id>`, sent inline with it.
    pub inline: Vec<InlineImage>,
    /// Files attached to the email.
    pub files: Vec<FileAttachment>,
}

pub struct FileAttachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

pub struct InlineImage {
    pub content_id: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// Plain text and HTML alternatives. With inline images, the HTML and its
/// images go together in a multipart/related part.
fn plain_and_html(plain: String, html: String, inline: Vec<InlineImage>) -> anyhow::Result<MultiPart> {
    if inline.is_empty() {
        return Ok(MultiPart::alternative_plain_html(plain, html));
    }
    let mut related = MultiPart::related().singlepart(SinglePart::html(html));
    for img in inline {
        let ct = ContentType::parse(&img.content_type).context("invalid image type")?;
        related = related.singlepart(Attachment::new_inline(img.content_id).body(img.data, ct));
    }
    Ok(MultiPart::alternative().singlepart(SinglePart::plain(plain)).multipart(related))
}

fn transport(s: &SmtpSettings, password: Option<String>) -> anyhow::Result<AsyncSmtpTransport<Tokio1Executor>> {
    let builder = match s.tls_mode {
        TlsMode::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&s.host)?,
        TlsMode::Starttls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&s.host)?,
        TlsMode::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&s.host),
    };
    let mut builder = builder.port(s.port as u16).timeout(Some(Duration::from_secs(20)));
    if let Some(user) = &s.username {
        builder = builder.credentials(Credentials::new(user.clone(), password.unwrap_or_default()));
    }
    Ok(builder.build())
}

/// Send with the given settings, whether or not SMTP is enabled.
async fn send_with(state: &AppState, s: &SmtpSettings, email: Email) -> anyhow::Result<()> {
    if s.host.is_empty() || s.from_address.is_empty() {
        anyhow::bail!("SMTP host and from address must be set first");
    }
    let password = s.password_enc.as_deref().map(|p| state.secrets.decrypt(p)).transpose()?;
    let from = Mailbox::new(s.from_name.clone(), s.from_address.parse().context("invalid from address")?);
    let mut builder = Message::builder().from(from).subject(email.subject);
    for to in email.to {
        builder = builder.to(to);
    }
    let msg = if email.files.is_empty() {
        match email.html {
            Some(html) => builder.multipart(plain_and_html(email.body, html, email.inline)?)?,
            None => builder.header(ContentType::TEXT_PLAIN).body(email.body)?,
        }
    } else {
        // multipart/mixed: the message itself, then each file.
        let mut mixed = match email.html {
            Some(html) => MultiPart::mixed().multipart(plain_and_html(email.body, html, email.inline)?),
            None => MultiPart::mixed().singlepart(SinglePart::plain(email.body)),
        };
        for f in email.files {
            let ct = ContentType::parse(&f.content_type).unwrap_or_else(|_| ContentType::parse("application/octet-stream").unwrap());
            mixed = mixed.singlepart(Attachment::new(f.filename).body(f.data, ct));
        }
        builder.multipart(mixed)?
    };
    transport(s, password)?.send(msg).await?;
    Ok(())
}

/// Send an email using the configured server. Fails if SMTP isn't enabled.
pub async fn send(state: &AppState, email: Email) -> anyhow::Result<()> {
    let s = load(&state.db).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    if !s.enabled {
        anyhow::bail!("SMTP is not enabled");
    }
    send_with(state, &s, email).await
}

#[derive(Deserialize)]
pub struct TestInput {
    /// Defaults to the signed-in admin's own email address.
    pub to: Option<String>,
}

#[derive(Serialize)]
pub struct TestResult {
    pub sent_to: String,
}

/// Send a test email with the saved settings (works before SMTP is enabled,
/// so the server can be checked first).
async fn send_test(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<TestInput>,
) -> AppResult<Json<TestResult>> {
    require_admin(&me)?;
    let to = clean(req.to)
        .or_else(|| me.email.clone())
        .ok_or_else(|| AppError::BadRequest("enter an address to send the test to".into()))?;
    let to_addr: lettre::Address =
        to.parse().map_err(|_| AppError::BadRequest(format!("'{to}' is not a valid email address")))?;
    let s = load(&state.db).await?;
    let email = Email {
        to: vec![Mailbox::new(None, to_addr)],
        subject: "OneTicket test email".into(),
        body: format!(
            "This is a test email from OneTicket, sent by {} to check the SMTP settings.\n\n\
             Server: {}:{} ({})\n",
            me.username,
            s.host,
            s.port,
            s.tls_mode.label()
        ),
        html: None,
        inline: Vec::new(),
        files: Vec::new(),
    };
    send_with(&state, &s, email).await.map_err(|e| {
        let reason = error_chain(&e);
        tracing::warn!("SMTP test to {to} failed: {reason}");
        AppError::BadRequest(format!("sending failed: {reason}"))
    })?;
    tracing::info!(admin = %me.username, "SMTP test email sent to {to}");
    Ok(Json(TestResult { sent_to: to }))
}

/// Key rotation (OLD_SECRET_KEY): re-seals the stored SMTP password under
/// the new key. A password that the new key already opens is left alone, so
/// this is safe to run on every start while OLD_SECRET_KEY is set.
pub async fn rekey(db: &sqlx::SqlitePool, old: &crate::crypto::SecretBox, new: &crate::crypto::SecretBox) -> anyhow::Result<()> {
    let sealed: Option<String> =
        sqlx::query_scalar("SELECT password_enc FROM smtp_settings WHERE id = 1").fetch_optional(db).await?.flatten();
    let Some(sealed) = sealed else { return Ok(()) };
    if new.decrypt(&sealed).is_ok() {
        return Ok(());
    }
    let plain = old.decrypt(&sealed).map_err(|_| anyhow::anyhow!("the SMTP password opens with neither SECRET_KEY nor OLD_SECRET_KEY"))?;
    sqlx::query("UPDATE smtp_settings SET password_enc = ? WHERE id = 1").bind(new.encrypt(&plain)?).execute(db).await?;
    tracing::info!("re-encrypted the SMTP password with the new SECRET_KEY");
    Ok(())
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_settings).put(put_settings)).route("/test", post(send_test))
}
