//! Email in: OneTicket reads a mailbox over IMAP (migration 0045).
//!
//! - A new email opens a ticket: the subject is its title, the text its
//!   description, the sender its contact, and its files the ticket's files.
//! - A reply naming an open ticket (`TICK00001` in the subject, as public
//!   note emails have) adds a note to it, with its files. From a contact on
//!   that ticket, it is a public note from the contact; from anyone else, an
//!   internal note saying who sent it, so staff decide what to do with it.
//!   A reply to a closed ticket opens a new one that refers to it.
//! - Senders who aren't contacts become contacts, unless admins turn that
//!   off; then their emails are ignored.
//! - Auto-replies, bounces, mailing lists and OneTicket's own emails are
//!   ignored, so two systems never answer each other forever.
//!
//! Only unread emails are read, and each is marked read once handled. Each
//! is also recorded by Message-ID, so it is never handled twice.

use std::{fmt::Debug, sync::Arc, time::Duration};

use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use mail_parser::{MessageParser, MimeHeaders};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_stream::StreamExt;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    smtp::{error_chain, TlsMode},
    tickets::{self, format_id, CreateTicket, Origin},
    users::{require_admin, User},
    AppState,
};

/// How often the background task looks whether a check is due.
const TICK: Duration = Duration::from_secs(30);
/// The longest one check may take, connecting included.
const CHECK_TIMEOUT: Duration = Duration::from_secs(120);
/// The most emails one check handles; the rest wait for the next.
const BATCH: usize = 50;

// --- Settings ---

/// The stored row. `password_enc` is sealed with `AppState::secrets`.
#[derive(sqlx::FromRow)]
pub struct MailInSettings {
    pub enabled: bool,
    pub host: String,
    pub port: i64,
    pub tls_mode: TlsMode,
    pub username: String,
    pub password_enc: Option<String>,
    pub folder: String,
    pub interval_minutes: i64,
    pub group_id: Option<i64>,
    pub create_contacts: bool,
    pub last_check_at: Option<String>,
    pub last_check_error: Option<String>,
}

/// What the admin API returns. The password is never sent back.
#[derive(Serialize)]
pub struct MailInView {
    pub enabled: bool,
    pub host: String,
    pub port: i64,
    pub tls_mode: TlsMode,
    pub username: String,
    pub has_password: bool,
    pub folder: String,
    pub interval_minutes: i64,
    pub group_id: Option<i64>,
    pub create_contacts: bool,
    pub last_check_at: Option<String>,
    pub last_check_error: Option<String>,
    /// The latest emails read, newest first.
    pub recent: Vec<Received>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Received {
    pub from_address: String,
    pub subject: String,
    pub outcome: String,
    pub ticket: Option<String>,
    pub detail: Option<String>,
    pub received_at: String,
}

#[derive(Deserialize)]
pub struct MailInInput {
    pub enabled: bool,
    pub host: String,
    pub port: i64,
    pub tls_mode: TlsMode,
    pub username: String,
    /// Empty or absent keeps the stored password; `clear_password` removes it.
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    pub folder: String,
    pub interval_minutes: i64,
    pub group_id: Option<i64>,
    pub create_contacts: bool,
}

pub async fn load(db: &sqlx::SqlitePool) -> AppResult<MailInSettings> {
    Ok(sqlx::query_as(
        "SELECT enabled, host, port, tls_mode, username, password_enc, folder, interval_minutes, group_id,
                create_contacts, last_check_at, last_check_error
         FROM mail_in_settings WHERE id = 1",
    )
    .fetch_one(db)
    .await?)
}

async fn view(db: &sqlx::SqlitePool) -> AppResult<MailInView> {
    let s = load(db).await?;
    let recent: Vec<(String, String, String, Option<i64>, Option<String>, String)> = sqlx::query_as(
        "SELECT from_address, subject, outcome, ticket_id, detail, received_at
         FROM mail_in_messages ORDER BY id DESC LIMIT 20",
    )
    .fetch_all(db)
    .await?;
    Ok(MailInView {
        enabled: s.enabled,
        host: s.host,
        port: s.port,
        tls_mode: s.tls_mode,
        username: s.username,
        has_password: s.password_enc.is_some(),
        folder: s.folder,
        interval_minutes: s.interval_minutes,
        group_id: s.group_id,
        create_contacts: s.create_contacts,
        last_check_at: s.last_check_at,
        last_check_error: s.last_check_error,
        recent: recent
            .into_iter()
            .map(|(from_address, subject, outcome, t, detail, received_at)| Received {
                from_address,
                subject,
                outcome,
                ticket: t.map(format_id),
                detail,
                received_at,
            })
            .collect(),
    })
}

/// GET /api/mail-in (admin)
async fn get_settings(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<MailInView>> {
    require_admin(&me)?;
    Ok(Json(view(&state.db).await?))
}

/// PUT /api/mail-in (admin)
async fn put_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<MailInInput>,
) -> AppResult<Json<MailInView>> {
    require_admin(&me)?;
    let host = req.host.trim().to_string();
    let username = req.username.trim().to_string();
    let folder = req.folder.trim().to_string();
    if !(1..=65535).contains(&req.port) {
        return Err(AppError::BadRequest("port must be between 1 and 65535".into()));
    }
    if !(1..=60).contains(&req.interval_minutes) {
        return Err(AppError::BadRequest("check every 1 to 60 minutes".into()));
    }
    if req.tls_mode == TlsMode::Starttls {
        return Err(AppError::BadRequest("use TLS (usually port 993) or no encryption".into()));
    }
    if folder.is_empty() {
        return Err(AppError::BadRequest("folder is required".into()));
    }
    if req.enabled && (host.is_empty() || username.is_empty()) {
        return Err(AppError::BadRequest("host and username are required".into()));
    }
    if let Some(g) = req.group_id {
        tickets::check_assignment(&state.db, Some(g), None, None).await?;
    }
    let current = load(&state.db).await?;
    let password_enc = if req.clear_password {
        None
    } else if let Some(p) = req.password.filter(|p| !p.is_empty()) {
        Some(state.secrets.encrypt(&p)?)
    } else {
        current.password_enc
    };
    if req.enabled && password_enc.is_none() {
        return Err(AppError::BadRequest("a password is required".into()));
    }
    sqlx::query(
        "UPDATE mail_in_settings SET enabled = ?, host = ?, port = ?, tls_mode = ?, username = ?, password_enc = ?,
            folder = ?, interval_minutes = ?, group_id = ?, create_contacts = ?,
            updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = 1",
    )
    .bind(req.enabled)
    .bind(&host)
    .bind(req.port)
    .bind(req.tls_mode)
    .bind(&username)
    .bind(password_enc)
    .bind(&folder)
    .bind(req.interval_minutes)
    .bind(req.group_id)
    .bind(req.create_contacts)
    .execute(&state.db)
    .await?;
    tracing::info!(admin = %me.username, "email in settings updated");
    Ok(Json(view(&state.db).await?))
}

#[derive(Serialize)]
pub struct CheckResult {
    /// Emails handled in this check.
    pub handled: usize,
    pub error: Option<String>,
}

/// POST /api/mail-in/check (admin): check the mailbox now, with the saved
/// settings, even before email in is turned on.
async fn check_now(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<CheckResult>> {
    require_admin(&me)?;
    let (handled, error) = match check(&state).await {
        Ok(n) => (n, None),
        Err(e) => (0, Some(error_chain(&e))),
    };
    Ok(Json(CheckResult { handled, error }))
}

/// Key rotation (OLD_SECRET_KEY): re-seals the stored password under the
/// new key, as `smtp::rekey` does.
pub async fn rekey(db: &sqlx::SqlitePool, old: &crate::crypto::SecretBox, new: &crate::crypto::SecretBox) -> anyhow::Result<()> {
    let sealed: Option<String> =
        sqlx::query_scalar("SELECT password_enc FROM mail_in_settings WHERE id = 1").fetch_optional(db).await?.flatten();
    let Some(sealed) = sealed else { return Ok(()) };
    if new.decrypt(&sealed).is_ok() {
        return Ok(());
    }
    let plain = old
        .decrypt(&sealed)
        .map_err(|_| anyhow::anyhow!("the email in password opens with neither SECRET_KEY nor OLD_SECRET_KEY"))?;
    sqlx::query("UPDATE mail_in_settings SET password_enc = ? WHERE id = 1").bind(new.encrypt(&plain)?).execute(db).await?;
    tracing::info!("re-encrypted the email in password with the new SECRET_KEY");
    Ok(())
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_settings).put(put_settings)).route("/check", post(check_now))
}

// --- Checking the mailbox ---

/// One check at a time, from the timer or "Check now".
static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Checks the mailbox when email in is on and a check is due.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        loop {
            tick.tick().await;
            let due: Result<bool, sqlx::Error> = sqlx::query_scalar(
                "SELECT enabled AND (last_check_at IS NULL OR last_check_at <=
                    strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || interval_minutes || ' minutes', '+20 seconds'))
                 FROM mail_in_settings WHERE id = 1",
            )
            .fetch_one(&state.db)
            .await;
            match due {
                Ok(true) => {
                    if let Err(e) = check(&state).await {
                        tracing::warn!("email in: {}", error_chain(&e));
                    }
                }
                Ok(false) => {}
                Err(e) => tracing::error!("email in: {e}"),
            }
        }
    });
}

/// Reads the unread emails, handles each and marks it read; records when
/// it ran and how it went. Returns how many emails were handled.
pub async fn check(state: &AppState) -> anyhow::Result<usize> {
    let _one = CHECKING.lock().await;
    let s = load(&state.db).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    let result = match tokio::time::timeout(CHECK_TIMEOUT, read_mailbox(state, &s)).await {
        Ok(r) => r,
        Err(_) => Err(anyhow::anyhow!("the mail server took too long")),
    };
    let error = result.as_ref().err().map(error_chain);
    sqlx::query(
        "UPDATE mail_in_settings SET last_check_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), last_check_error = ? WHERE id = 1",
    )
    .bind(&error)
    .execute(&state.db)
    .await?;
    if let Ok(n) = &result {
        if *n > 0 {
            state.live.tickets_changed();
        }
    }
    result
}

/// Anything IMAP can talk over: TLS, or plain TCP.
trait Io: AsyncRead + AsyncWrite + Unpin + Send + Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + Debug> Io for T {}

async fn connect(s: &MailInSettings) -> anyhow::Result<Box<dyn Io>> {
    if s.host.is_empty() {
        anyhow::bail!("the mail server isn't set");
    }
    let tcp = tokio::net::TcpStream::connect((s.host.as_str(), s.port as u16)).await?;
    match s.tls_mode {
        TlsMode::Tls => {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                .with_safe_default_protocol_versions()?
                .with_root_certificates(roots)
                .with_no_client_auth();
            let name = rustls::pki_types::ServerName::try_from(s.host.clone())?;
            let tls = tokio_rustls::TlsConnector::from(Arc::new(config)).connect(name, tcp).await?;
            Ok(Box::new(tls))
        }
        TlsMode::None => Ok(Box::new(tcp)),
        TlsMode::Starttls => anyhow::bail!("STARTTLS isn't supported for email in; use TLS"),
    }
}

async fn read_mailbox(state: &AppState, s: &MailInSettings) -> anyhow::Result<usize> {
    let password = match &s.password_enc {
        Some(p) => state.secrets.decrypt(p)?,
        None => anyhow::bail!("no password is set"),
    };
    let mut client = async_imap::Client::new(connect(s).await?);
    // The server's greeting.
    let _ = client.read_response().await;
    let mut session = client.login(&s.username, &password).await.map_err(|(e, _)| e)?;
    session.select(&s.folder).await?;
    let mut uids: Vec<u32> = session.uid_search("UNSEEN").await?.into_iter().collect();
    uids.sort_unstable();
    uids.truncate(BATCH);
    let mut handled = 0;
    for uid in uids {
        let mut raw = None;
        {
            let fetches = session.uid_fetch(uid.to_string(), "BODY.PEEK[]").await?;
            tokio::pin!(fetches);
            while let Some(f) = fetches.next().await {
                if let Some(body) = f?.body() {
                    raw = Some(body.to_vec());
                }
            }
        }
        if let Some(raw) = raw {
            handle(state, s, &raw).await.map_err(|e| anyhow::anyhow!("{e}"))?;
            handled += 1;
        }
        let stored = session.uid_store(uid.to_string(), "+FLAGS (\\Seen)").await?;
        tokio::pin!(stored);
        while let Some(r) = stored.next().await {
            r?;
        }
    }
    session.logout().await?;
    Ok(handled)
}

// --- Handling one email ---

/// An email, as far as OneTicket cares.
#[derive(Debug, PartialEq)]
pub struct Incoming {
    pub message_id: String,
    pub from_name: Option<String>,
    pub from: String,
    pub subject: String,
    pub text: String,
    /// Why it's ignored without a look at the database, if it is.
    pub skip: Option<&'static str>,
    pub files: Vec<(String, String, Vec<u8>)>,
}

/// Parses a raw email. None if it can't be read at all.
pub fn parse(raw: &[u8]) -> Option<Incoming> {
    let msg = MessageParser::default().parse(raw)?;
    let from = msg.from().and_then(|a| a.first());
    let address = from.and_then(|a| a.address()).map(|a| a.trim().to_lowercase()).unwrap_or_default();
    let header = |name: &str| msg.header_raw(name).map(|v| v.trim().to_ascii_lowercase());
    let skip = if address.is_empty() || !address.contains('@') {
        Some("no sender address")
    } else if header("Auto-Submitted").is_some_and(|v| v != "no") {
        Some("an automatic email")
    } else if header("Precedence").is_some_and(|v| ["bulk", "junk", "list", "auto_reply"].contains(&v.as_str())) {
        Some("a bulk or list email")
    } else if header("X-Autoreply").is_some() || header("X-Autorespond").is_some() || header("List-Id").is_some() {
        Some("an automatic or list email")
    } else if address.starts_with("mailer-daemon@") || address.starts_with("postmaster@") {
        Some("a bounce")
    } else {
        None
    };
    let message_id = match msg.message_id() {
        Some(id) if !id.trim().is_empty() => id.trim().to_string(),
        _ => {
            use sha2::Digest;
            let hex: String = sha2::Sha256::digest(raw).iter().map(|b| format!("{b:02x}")).collect();
            format!("sha256:{hex}")
        }
    };
    let files = msg
        .attachments()
        .filter_map(|p| {
            let data = p.contents().to_vec();
            if data.is_empty() {
                return None;
            }
            let name = p.attachment_name().unwrap_or("file").to_string();
            let ct = p
                .content_type()
                .map(|c| match c.subtype() {
                    Some(sub) => format!("{}/{}", c.ctype(), sub),
                    None => c.ctype().to_string(),
                })
                .unwrap_or_default();
            Some((name, crate::attachments::clean_type(Some(&ct)), data))
        })
        .collect();
    Some(Incoming {
        message_id,
        from_name: from.and_then(|a| a.name()).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
        from: address,
        subject: msg.subject().unwrap_or("").trim().to_string(),
        text: strip_quoted(&msg.body_text(0).unwrap_or_default()),
        skip,
        files,
    })
}

/// The ticket a subject names: the first `TICK…` word that parses.
pub fn ticket_ref(subject: &str) -> Option<i64> {
    subject
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() > 4 && w[..4].eq_ignore_ascii_case("TICK"))
        .find_map(|w| tickets::parse_id(&w.to_ascii_uppercase()))
}

/// The new text of a reply: everything before the quoted email it answers
/// ("On … wrote:", "-----Original Message-----", an Outlook "From:" block,
/// or `>` lines), trimmed.
pub fn strip_quoted(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    let mut end = lines.len();
    for (i, line) in lines.iter().enumerate() {
        let l = line.trim();
        let wrote = (l.starts_with("On ") && l.ends_with("wrote:"))
            || (l.starts_with("On ") && lines.get(i + 1).is_some_and(|n| n.trim().ends_with("wrote:")));
        let original = l.starts_with("-----Original Message-----") || l.starts_with("________________");
        let outlook = l.starts_with("From:") && i > 0 && lines[i - 1].trim().is_empty() && lines[i + 1..].iter().take(4).any(|n| n.trim().starts_with("Sent:") || n.trim().starts_with("Subject:"));
        if wrote || original || outlook {
            end = i;
            break;
        }
    }
    let kept: Vec<&str> = lines[..end].iter().copied().filter(|l| !l.trim_start().starts_with('>')).collect();
    kept.join("\n").trim().to_string()
}

/// Records an email as read, with what came of it. False if it was already
/// recorded (handled before).
async fn record(db: &sqlx::SqlitePool, m: &Incoming, outcome: &str, ticket: Option<i64>, detail: Option<String>) -> AppResult<bool> {
    let done = sqlx::query(
        "INSERT INTO mail_in_messages (message_id, from_address, subject, outcome, ticket_id, detail)
         VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (message_id) DO NOTHING",
    )
    .bind(&m.message_id)
    .bind(&m.from)
    .bind(m.subject.chars().take(300).collect::<String>())
    .bind(outcome)
    .bind(ticket)
    .bind(detail)
    .execute(db)
    .await?
    .rows_affected();
    Ok(done == 1)
}

/// The sender's contact: by email address, made if allowed.
async fn contact_for(db: &sqlx::SqlitePool, m: &Incoming, create: bool) -> AppResult<Option<(i64, String)>> {
    let found: Option<(i64, String)> =
        sqlx::query_as("SELECT id, name FROM contacts WHERE lower(email) = ? ORDER BY id LIMIT 1")
            .bind(&m.from)
            .fetch_optional(db)
            .await?;
    if found.is_some() || !create {
        return Ok(found);
    }
    let name = m.from_name.clone().unwrap_or_else(|| m.from.clone());
    let id = sqlx::query("INSERT INTO contacts (name, email) VALUES (?, ?)")
        .bind(&name)
        .bind(&m.from)
        .execute(db)
        .await?
        .last_insert_rowid();
    Ok(Some((id, name)))
}

/// Stores the email's files on the ticket (and note), as OneTicket.
/// Returns the names of files left out for size.
async fn store_files(db: &sqlx::SqlitePool, m: &Incoming, ticket: i64, note: Option<i64>, system: i64) -> AppResult<Vec<String>> {
    let mut too_big = Vec::new();
    for (name, ct, data) in &m.files {
        if crate::attachments::check_size(db, data.len()).await.is_err() {
            too_big.push(name.clone());
            continue;
        }
        crate::attachments::store(db, ticket, note, name, ct, data, system).await?;
    }
    Ok(too_big)
}

fn too_big_note(names: &[String]) -> Option<String> {
    (!names.is_empty()).then(|| format!("files too large to keep: {}", names.join(", ")))
}

pub async fn handle(state: &AppState, s: &MailInSettings, raw: &[u8]) -> AppResult<()> {
    let db = &state.db;
    let Some(m) = parse(raw) else {
        tracing::warn!("email in: an email couldn't be read, skipped");
        return Ok(());
    };
    // Already handled (e.g. marking it read failed last time).
    let seen: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM mail_in_messages WHERE message_id = ?)")
        .bind(&m.message_id)
        .fetch_one(db)
        .await?;
    if seen {
        return Ok(());
    }
    let own = crate::smtp::load(db).await?.from_address.trim().to_lowercase();
    let skip = m.skip.or((!own.is_empty() && m.from == own).then_some("sent by OneTicket itself"));
    if let Some(why) = skip {
        record(db, &m, "ignored", None, Some(why.into())).await?;
        return Ok(());
    }
    let Some((contact, name)) = contact_for(db, &m, s.create_contacts).await? else {
        record(db, &m, "ignored", None, Some("the sender isn't a contact".into())).await?;
        return Ok(());
    };
    let system = User::system(db).await?;
    let system_id = system.id;

    // A reply to an open ticket: a note on it.
    let target: Option<(i64, String)> = match ticket_ref(&m.subject) {
        Some(t) => sqlx::query_as("SELECT id, status FROM tickets WHERE id = ?").bind(t).fetch_optional(db).await?,
        None => None,
    };
    if let Some((tid, status)) = &target {
        if status != "closed" {
            let on_ticket: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ticket_contacts WHERE ticket_id = ? AND contact_id = ?)")
                    .bind(tid)
                    .bind(contact)
                    .fetch_one(db)
                    .await?;
            let body = if m.text.is_empty() { "(no text)".to_string() } else { m.text.clone() };
            let (body, label, public) = if on_ticket {
                (body, format!("{name} (contact)"), true)
            } else {
                (format!("Email from {name} <{}>, who isn't a contact on this ticket:\n\n{body}", m.from), format!("{name} (email)"), false)
            };
            let mut tx = db.begin().await?;
            let note = sqlx::query(
                "INSERT INTO ticket_notes (ticket_id, author_id, author_label, contact_id, body, is_public, email_status, email_error)
                 VALUES (?, NULL, ?, ?, ?, ?, 'skipped', 'received by email')",
            )
            .bind(tid)
            .bind(&label)
            .bind(on_ticket.then_some(contact))
            .bind(&body)
            .bind(public)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
            sqlx::query("UPDATE tickets SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
                .bind(tid)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            let too_big = store_files(db, &m, *tid, Some(note), system_id).await?;
            use crate::notifications::{notify_as, snippet, Kind, Who};
            notify_as(state, Who::Followers, *tid, Kind::Note, system_id, format!("{name}: {}", snippet(&body)));
            let detail = if on_ticket { too_big_note(&too_big) } else { Some("from someone not on the ticket: internal note".into()) };
            record(db, &m, "note", Some(*tid), detail).await?;
            return Ok(());
        }
    }

    // Anything else: a new ticket.
    let mut description = m.text.clone();
    if let Some((tid, _)) = &target {
        description = format!("Follow-up to {}, which is closed.\n\n{description}", format_id(*tid));
    }
    let title = if m.subject.is_empty() { format!("Email from {name}") } else { m.subject.chars().take(200).collect() };
    let req = CreateTicket {
        title,
        impact: None,
        degradation: None,
        priority: None,
        description,
        parent_id: None,
        assignee_id: None,
        assignment_group_id: s.group_id.map(Some),
        contact_ids: vec![contact],
        ci_ids: vec![],
    };
    let tid = tickets::create_ticket(state, &system, req, Origin::Staff).await?;
    let too_big = store_files(db, &m, tid, None, system_id).await?;
    record(db, &m, "ticket", Some(tid), too_big_note(&too_big)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str = "From: Ann Example <Ann@Example.com>\r\n\
To: help@example.com\r\n\
Subject: Re: Update on TICK00042: VPN drops\r\n\
Message-ID: <abc@example.com>\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
It dropped again at 14:05.\r\n\
\r\n\
On Mon, 7 Dec 2026 at 10:00, Help <help@example.com> wrote:\r\n\
> Did it drop again?\r\n";

    #[test]
    fn reads_a_reply() {
        let m = parse(PLAIN.as_bytes()).unwrap();
        assert_eq!(m.from, "ann@example.com");
        assert_eq!(m.from_name.as_deref(), Some("Ann Example"));
        assert_eq!(m.message_id, "abc@example.com");
        assert_eq!(m.text, "It dropped again at 14:05.");
        assert_eq!(m.skip, None);
        assert_eq!(ticket_ref(&m.subject), Some(42));
    }

    #[test]
    fn ignores_automatic_mail() {
        let auto = PLAIN.replace("Message-ID", "Auto-Submitted: auto-replied\r\nMessage-ID");
        assert!(parse(auto.as_bytes()).unwrap().skip.is_some());
        let list = PLAIN.replace("Message-ID", "List-Id: <x.example.com>\r\nMessage-ID");
        assert!(parse(list.as_bytes()).unwrap().skip.is_some());
        let bounce = PLAIN.replace("Ann Example <Ann@Example.com>", "MAILER-DAEMON@example.com");
        assert!(parse(bounce.as_bytes()).unwrap().skip.is_some());
        let human = PLAIN.replace("Message-ID", "Auto-Submitted: no\r\nMessage-ID");
        assert!(parse(human.as_bytes()).unwrap().skip.is_none());
    }

    #[test]
    fn finds_ticket_references() {
        assert_eq!(ticket_ref("Update on TICK00001: x"), Some(1));
        assert_eq!(ticket_ref("[tick010000] re"), Some(10000));
        assert_eq!(ticket_ref("TICKET printer broken"), None);
        assert_eq!(ticket_ref("no ref"), None);
    }

    #[test]
    fn strips_quoted_replies() {
        assert_eq!(strip_quoted("Thanks!\n\n-----Original Message-----\nFrom: x"), "Thanks!");
        assert_eq!(strip_quoted("Yes.\n\nFrom: Help\nSent: Monday\nSubject: Re"), "Yes.");
        assert_eq!(strip_quoted("Fine\nOn Mon, Ann\n<a@b> wrote:\n> old"), "Fine");
        assert_eq!(strip_quoted("A\n> quoted\nB"), "A\nB");
        assert_eq!(strip_quoted("From: here is fine"), "From: here is fine");
    }

    #[test]
    fn keeps_attachments_and_makes_up_missing_ids() {
        let raw = "From: bob@example.com\r\nSubject: Printer\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nIt jams.\r\n\
--b\r\nContent-Type: text/plain; name=log.txt\r\nContent-Disposition: attachment; filename=log.txt\r\n\r\nE42\r\n--b--\r\n";
        let m = parse(raw.as_bytes()).unwrap();
        assert!(m.message_id.starts_with("sha256:"));
        assert_eq!(m.text, "It jams.");
        assert_eq!(m.files.len(), 1);
        assert_eq!(m.files[0].0, "log.txt");
        assert_eq!(m.files[0].1, "text/plain");
    }

    async fn state() -> AppState {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        AppState {
            db,
            config: Arc::new(crate::config::Config::for_tests()),
            http: reqwest::Client::new(),
            secrets: crate::crypto::SecretBox::from_key(&[7u8; 32]).unwrap(),
            monitors: crate::monitors::Checker::new().unwrap(),
            live: crate::live::Live::new(),
            presence: Default::default(),
            login_limiter: Default::default(),
            encrypted: false,
            portal: false,
        }
    }

    fn email(id: &str, from: &str, subject: &str, body: &str) -> Vec<u8> {
        format!("From: {from}\r\nSubject: {subject}\r\nMessage-ID: <{id}>\r\nContent-Type: text/plain\r\n\r\n{body}\r\n").into_bytes()
    }

    #[tokio::test]
    async fn emails_open_tickets_and_add_notes() {
        let st = state().await;
        let db = &st.db;
        let s = load(db).await.unwrap();
        let raw = "From: Ann <ann@example.com>\r\nSubject: Printer jams\r\nMessage-ID: <1@x>\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nIt jams.\r\n\
--b\r\nContent-Type: text/plain; name=log.txt\r\nContent-Disposition: attachment; filename=log.txt\r\n\r\nE42\r\n--b--\r\n";
        handle(&st, &s, raw.as_bytes()).await.unwrap();
        // The same email again does nothing.
        handle(&st, &s, raw.as_bytes()).await.unwrap();
        let tickets: Vec<(i64, String, String)> = sqlx::query_as("SELECT id, title, description FROM tickets").fetch_all(db).await.unwrap();
        assert_eq!(tickets.len(), 1);
        let (t, title, description) = tickets[0].clone();
        assert_eq!((title.as_str(), description.as_str()), ("Printer jams", "It jams."));
        let contact: (i64, String) = sqlx::query_as(
            "SELECT c.id, c.name FROM ticket_contacts tc JOIN contacts c ON c.id = tc.contact_id WHERE tc.ticket_id = ?",
        )
        .bind(t)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(contact.1, "Ann");
        let files: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ticket_attachments WHERE ticket_id = ? AND note_id IS NULL")
            .bind(t)
            .fetch_one(db)
            .await
            .unwrap();
        assert_eq!(files, 1);

        // A reply from the contact: a public note; from someone else: internal.
        let subject = format!("Re: Update on {}: Printer jams", format_id(t));
        handle(&st, &s, &email("2@x", "ann@example.com", &subject, "Still jams.\r\n> old")).await.unwrap();
        handle(&st, &s, &email("3@x", "Eve <eve@example.com>", &subject, "Me too")).await.unwrap();
        let notes: Vec<(String, bool, Option<i64>)> =
            sqlx::query_as("SELECT body, is_public, contact_id FROM ticket_notes WHERE ticket_id = ? ORDER BY id")
                .bind(t)
                .fetch_all(db)
                .await
                .unwrap();
        assert_eq!(notes[0], ("Still jams.".to_string(), true, Some(contact.0)));
        assert!(!notes[1].1 && notes[1].0.contains("eve@example.com") && notes[1].2.is_none());

        // A reply to a closed ticket opens a new one that refers to it.
        sqlx::query("UPDATE tickets SET status = 'closed' WHERE id = ?").bind(t).execute(db).await.unwrap();
        handle(&st, &s, &email("4@x", "ann@example.com", &subject, "Back again")).await.unwrap();
        let follow: String = sqlx::query_scalar("SELECT description FROM tickets ORDER BY id DESC LIMIT 1").fetch_one(db).await.unwrap();
        assert!(follow.starts_with(&format!("Follow-up to {}", format_id(t))));

        // Unknown senders are ignored when contacts aren't made.
        sqlx::query("UPDATE mail_in_settings SET create_contacts = 0").execute(db).await.unwrap();
        let s = load(db).await.unwrap();
        handle(&st, &s, &email("5@x", "zed@example.com", "Hello", "Hi")).await.unwrap();
        let outcomes: Vec<String> =
            sqlx::query_scalar("SELECT outcome FROM mail_in_messages ORDER BY id").fetch_all(db).await.unwrap();
        assert_eq!(outcomes, vec!["ticket", "note", "note", "ticket", "ignored"]);
    }
}
