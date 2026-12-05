//! Contact access (migration 0044): contacts, who never sign in, can see
//! their ticket and reply to it through a single-use emailed link.
//!
//! 1. Staff press *Send access link* for a contact on a ticket:
//!    `POST /api/tickets/{id}/contact-access {contact_id}`. The contact gets
//!    an email with `<PORTAL_PUBLIC_URL>/c/<token>`, valid for LINK_DAYS.
//! 2. Opening it on the service portal redeems the token once
//!    (`POST /api/portal/contact/redeem`) for a short session cookie
//!    (SESSION_DAYS) that only reaches that one ticket. Using the link again
//!    fails, so a forwarded or leaked email that was already opened is
//!    useless; a new link can always be sent.
//! 3. With the session the contact sees the ticket's public notes and can
//!    reply (a public note marked as from the contact, not emailed, and not
//!    counted as the team responding for the SLA).
//!
//! Tokens are 32 random bytes; only their SHA-256 is stored.

use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use axum_extra::extract::{
    cookie::{Cookie, SameSite},
    CookieJar,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        session::{random_token, token_hash},
        CurrentUser,
    },
    error::{AppError, AppResult},
    notes, tickets, AppState,
};

/// How long an emailed link can be redeemed.
pub const LINK_DAYS: i64 = 7;
/// How long a redeemed link's session lasts.
pub const SESSION_DAYS: i64 = 1;
pub const COOKIE: &str = "oneticket_contact";
const COOKIE_PATH: &str = "/api/portal/contact";

#[derive(Deserialize)]
pub struct SendLink {
    pub contact_id: i64,
}

#[derive(Serialize)]
pub struct Sent {
    pub to: String,
    pub expires_at: String,
}

/// The link's address: the service portal's public URL and the token.
pub fn link(portal_url: &str, token: &str) -> String {
    format!("{}/c/{token}", portal_url.trim_end_matches('/'))
}

/// Makes a link for a contact on a ticket; returns (token, expires_at).
pub async fn create_link(db: &sqlx::SqlitePool, ticket: i64, contact: i64, by: Option<i64>) -> AppResult<(String, String)> {
    let token = random_token(32);
    let expires: String = sqlx::query_scalar(
        "INSERT INTO contact_links (token_hash, ticket_id, contact_id, created_by, expires_at)
         VALUES (?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?)) RETURNING expires_at",
    )
    .bind(token_hash(&token))
    .bind(ticket)
    .bind(contact)
    .bind(by)
    .bind(format!("+{LINK_DAYS} days"))
    .fetch_one(db)
    .await?;
    Ok((token, expires))
}

/// POST /api/tickets/{id}/contact-access (staff): emails a contact on the
/// ticket a link, and records that in an internal note.
async fn send_link(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<SendLink>,
) -> AppResult<Json<Sent>> {
    let ticket = notes::ticket_id(&state, &id).await?;
    tickets::ensure_not_closed(&state.db, ticket).await?;
    let portal = state.config.portal_public_url.clone().ok_or_else(|| {
        AppError::BadRequest("set PORTAL_PUBLIC_URL (the service portal's address) so links point somewhere contacts can open".into())
    })?;
    let row: Option<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT c.name, c.email, t.title FROM ticket_contacts tc JOIN contacts c ON c.id = tc.contact_id
         JOIN tickets t ON t.id = tc.ticket_id WHERE tc.ticket_id = ? AND tc.contact_id = ?",
    )
    .bind(ticket)
    .bind(req.contact_id)
    .fetch_optional(&state.db)
    .await?;
    let (name, email, title) = row.ok_or_else(|| AppError::BadRequest("that contact isn't on this ticket".into()))?;
    let addr: lettre::Address = email
        .as_deref()
        .ok_or_else(|| AppError::BadRequest(format!("{name} has no email address")))?
        .parse()
        .map_err(|_| AppError::BadRequest(format!("{name}'s email address isn't valid")))?;
    let (token, expires_at) = create_link(&state.db, ticket, req.contact_id, Some(me.id)).await?;
    let url = link(&portal, &token);
    let tid = tickets::format_id(ticket);
    let body = format!(
        "Hello {name},\n\nYou can see the progress of {tid} ({title}) and reply to it here:\n\n{url}\n\n\
         The link works once and until {expires_at}. If it has been used or has expired, ask us for a new one.\n\n--\nReference: {tid}\n"
    );
    let html = format!(
        "<p>Hello {n},</p><p>You can see the progress of {tid} ({t}) and reply to it here:</p>\
         <p><a href=\"{u}\">Open {tid}</a></p><p>The link works once and until {e}. If it has been used or has expired, ask us for a new one.</p>\
         <p style=\"color:#888\">Reference: {tid}</p>",
        n = notes::escape_html(&name),
        t = notes::escape_html(&title),
        u = notes::escape_html(&url),
        e = notes::escape_html(&expires_at),
    );
    let email = crate::smtp::Email {
        to: vec![lettre::message::Mailbox::new(Some(name.clone()), addr.clone())],
        subject: format!("[{tid}] Follow your ticket: {title}"),
        body,
        html: Some(html),
        inline: vec![],
        files: Vec::new(),
    };
    if let Err(e) = crate::smtp::send(&state, email).await {
        // The unsent link is useless; don't leave it redeemable.
        sqlx::query("DELETE FROM contact_links WHERE token_hash = ?").bind(token_hash(&token)).execute(&state.db).await?;
        return Err(AppError::BadRequest(format!("the email couldn't be sent: {}", crate::smtp::error_chain(&e))));
    }
    sqlx::query("INSERT INTO ticket_notes (ticket_id, author_id, body, is_public) VALUES (?, ?, ?, 0)")
        .bind(ticket)
        .bind(me.id)
        .bind(format!("Sent an access link to {name} <{addr}>, valid until {expires_at}."))
        .execute(&state.db)
        .await?;
    state.live.tickets_changed();
    Ok(Json(Sent { to: format!("{name} <{addr}>"), expires_at }))
}

/// For tickets.rs: `/api/tickets/{id}/contact-access`.
pub fn ticket_route() -> axum::routing::MethodRouter<AppState> {
    post(send_link)
}

/// Redeems a link: marks it used and starts a session for its ticket and
/// contact. Returns the session token, or None if the link is unknown, used
/// or expired (all the same to the caller).
pub async fn redeem(db: &sqlx::SqlitePool, token: &str) -> AppResult<Option<String>> {
    let mut tx = db.begin().await?;
    let row: Option<(i64, i64)> = sqlx::query_as(
        "UPDATE contact_links SET used_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE token_hash = ? AND used_at IS NULL AND expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         RETURNING ticket_id, contact_id",
    )
    .bind(token_hash(token))
    .fetch_optional(&mut *tx)
    .await?;
    let Some((ticket, contact)) = row else { return Ok(None) };
    sqlx::query("DELETE FROM contact_sessions WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%SZ', 'now')").execute(&mut *tx).await?;
    let session = random_token(32);
    sqlx::query(
        "INSERT INTO contact_sessions (token_hash, ticket_id, contact_id, expires_at)
         VALUES (?, ?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?))",
    )
    .bind(token_hash(&session))
    .bind(ticket)
    .bind(contact)
    .bind(format!("+{SESSION_DAYS} days"))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(session))
}

/// The (ticket, contact, contact name) a session reaches, if it's live and
/// the contact is still on the ticket.
pub async fn session(db: &sqlx::SqlitePool, token: &str) -> AppResult<Option<(i64, i64, String)>> {
    Ok(sqlx::query_as(
        "SELECT s.ticket_id, s.contact_id, c.name FROM contact_sessions s
         JOIN contacts c ON c.id = s.contact_id
         JOIN ticket_contacts tc ON tc.ticket_id = s.ticket_id AND tc.contact_id = s.contact_id
         WHERE s.token_hash = ? AND s.expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
    )
    .bind(token_hash(token))
    .fetch_optional(db)
    .await?)
}

async fn current(state: &AppState, jar: &CookieJar) -> AppResult<(i64, i64, String)> {
    let token = jar.get(COOKIE).map(|c| c.value().to_string()).ok_or(AppError::Unauthorized)?;
    session(&state.db, &token).await?.ok_or(AppError::Unauthorized)
}

#[derive(Deserialize)]
pub struct Redeem {
    pub token: String,
}

/// POST /api/portal/contact/redeem {token}
async fn redeem_handler(State(state): State<AppState>, jar: CookieJar, Json(req): Json<Redeem>) -> AppResult<(CookieJar, Json<serde_json::Value>)> {
    let token = req.token.trim();
    let valid = token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit());
    let session = if valid { redeem(&state.db, token).await? } else { None };
    let session = session.ok_or_else(|| {
        AppError::BadRequest("this link has already been used or has expired: ask for a new one".into())
    })?;
    let cookie = Cookie::build((COOKIE, session))
        .path(COOKIE_PATH)
        .http_only(true)
        .secure(state.config.cookie_secure)
        .same_site(SameSite::Strict)
        .max_age(time::Duration::days(SESSION_DAYS))
        .build();
    Ok((jar.add(cookie), Json(serde_json::json!({ "ok": true }))))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct PublicNote {
    pub id: i64,
    pub author: Option<String>,
    pub body: String,
    pub from_contact: bool,
    pub created_at: String,
    #[sqlx(skip)]
    pub files: Vec<crate::attachments::FileRef>,
}

#[derive(Serialize)]
pub struct ContactTicket {
    pub id: String,
    pub title: String,
    pub status: String,
    pub created_at: String,
    pub contact: String,
    pub notes: Vec<PublicNote>,
}

async fn load_ticket(state: &AppState, ticket: i64, contact: String) -> AppResult<ContactTicket> {
    let (title, status, created_at): (String, String, String) =
        sqlx::query_as("SELECT title, status, created_at FROM tickets WHERE id = ?").bind(ticket).fetch_one(&state.db).await?;
    let mut notes: Vec<PublicNote> = sqlx::query_as(
        "SELECT n.id, COALESCE(NULLIF(u.display_name, ''), u.username, n.author_label) AS author, n.body,
                n.contact_id IS NOT NULL AS from_contact, n.created_at
         FROM ticket_notes n LEFT JOIN users u ON u.id = n.author_id
         WHERE n.ticket_id = ? AND n.is_public ORDER BY n.id",
    )
    .bind(ticket)
    .fetch_all(&state.db)
    .await?;
    let mut files = crate::attachments::public_by_note(&state.db, ticket).await?;
    for n in &mut notes {
        n.files = files.remove(&n.id).unwrap_or_default();
    }
    Ok(ContactTicket { id: tickets::format_id(ticket), title, status, created_at, contact, notes })
}

/// GET /api/portal/contact/ticket: the session's ticket and public notes.
async fn ticket(State(state): State<AppState>, jar: CookieJar) -> AppResult<Json<ContactTicket>> {
    let (ticket, _, name) = current(&state, &jar).await?;
    Ok(Json(load_ticket(&state, ticket, name).await?))
}

#[derive(Deserialize)]
pub struct Reply {
    pub body: String,
}

/// Adds a contact's reply. Public, not emailed, marked as from the contact.
pub async fn add_reply(db: &sqlx::SqlitePool, ticket: i64, contact: i64, name: &str, body: &str) -> AppResult<()> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT INTO ticket_notes (ticket_id, author_id, author_label, contact_id, body, is_public, email_status, email_error)
         VALUES (?, NULL, ?, ?, ?, 1, 'skipped', 'written by the contact')",
    )
    .bind(ticket)
    .bind(format!("{name} (contact)"))
    .bind(contact)
    .bind(body)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE tickets SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?").bind(ticket).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

/// GET /api/portal/contact/files/{file}: a file on a public note of the
/// session's ticket.
async fn download(State(state): State<AppState>, jar: CookieJar, Path(file): Path<i64>) -> AppResult<axum::response::Response> {
    let (ticket, _, _) = current(&state, &jar).await?;
    crate::attachments::public_download(&state.db, ticket, file).await
}

/// POST /api/portal/contact/notes {body}
async fn reply(State(state): State<AppState>, jar: CookieJar, Json(req): Json<Reply>) -> AppResult<Json<ContactTicket>> {
    let (ticket, contact, name) = current(&state, &jar).await?;
    tickets::ensure_not_closed(&state.db, ticket).await?;
    let body = req.body.trim();
    if body.is_empty() {
        return Err(AppError::BadRequest("the reply is empty".into()));
    }
    if body.chars().count() > 20_000 {
        return Err(AppError::BadRequest("the reply is too long".into()));
    }
    add_reply(&state.db, ticket, contact, &name, body).await?;
    if let Some(system) = sqlx::query_scalar::<_, i64>(crate::users::SYSTEM_USER_SQL).fetch_optional(&state.db).await? {
        use crate::notifications::{notify_as, snippet, Kind, Who};
        notify_as(&state, Who::Followers, ticket, Kind::Note, system, format!("{name}: {}", snippet(body)));
    }
    state.live.tickets_changed();
    Ok(Json(load_ticket(&state, ticket, name).await?))
}

/// POST /api/portal/contact/logout
async fn logout(State(state): State<AppState>, jar: CookieJar) -> AppResult<CookieJar> {
    if let Some(c) = jar.get(COOKIE) {
        sqlx::query("DELETE FROM contact_sessions WHERE token_hash = ?").bind(token_hash(c.value())).execute(&state.db).await?;
    }
    Ok(jar.remove(Cookie::build(COOKIE).path(COOKIE_PATH)))
}

/// Mounted at /api/portal/contact on the portal's server only.
pub fn portal_router() -> Router<AppState> {
    Router::new()
        .route("/redeem", post(redeem_handler))
        .route("/ticket", get(ticket))
        .route("/notes", post(reply))
        .route("/logout", post(logout))
        .route("/files/{file}", get(download))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn db() -> (sqlx::SqlitePool, i64, i64) {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let t = sqlx::query("INSERT INTO tickets (title) VALUES ('Printer')").execute(&db).await.unwrap().last_insert_rowid();
        let c = sqlx::query("INSERT INTO contacts (name, email) VALUES ('Sam', 'sam@example.com')").execute(&db).await.unwrap().last_insert_rowid();
        sqlx::query("INSERT INTO ticket_contacts (ticket_id, contact_id, position) VALUES (?, ?, 0)").bind(t).bind(c).execute(&db).await.unwrap();
        (db, t, c)
    }

    #[test]
    fn links_point_at_the_portal() {
        assert_eq!(link("https://help.example.com/", "ab"), "https://help.example.com/c/ab");
    }

    #[tokio::test]
    async fn links_work_once() {
        let (db, t, c) = db().await;
        let (token, _) = create_link(&db, t, c, None).await.unwrap();
        let s = redeem(&db, &token).await.unwrap().expect("first use works");
        assert!(redeem(&db, &token).await.unwrap().is_none(), "second use fails");
        assert!(redeem(&db, "nope").await.unwrap().is_none());
        assert_eq!(session(&db, &s).await.unwrap(), Some((t, c, "Sam".into())));
        // The session only lasts while the contact is on the ticket.
        sqlx::query("DELETE FROM ticket_contacts").execute(&db).await.unwrap();
        assert_eq!(session(&db, &s).await.unwrap(), None);
    }

    #[tokio::test]
    async fn expired_links_fail() {
        let (db, t, c) = db().await;
        let (token, _) = create_link(&db, t, c, None).await.unwrap();
        sqlx::query("UPDATE contact_links SET expires_at = '2000-01-01T00:00:00Z'").execute(&db).await.unwrap();
        assert!(redeem(&db, &token).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn replies_are_public_and_not_a_response() {
        let (db, t, c) = db().await;
        add_reply(&db, t, c, "Sam", "Still broken").await.unwrap();
        let (label, public, responded): (String, bool, Option<String>) = sqlx::query_as(
            "SELECT n.author_label, n.is_public, t.responded_at FROM ticket_notes n JOIN tickets t ON t.id = n.ticket_id",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!((label.as_str(), public, responded), ("Sam (contact)", true, None));
    }
}
