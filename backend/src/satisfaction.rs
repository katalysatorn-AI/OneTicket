//! Satisfaction surveys (migration 0049).
//!
//! When an admin turns surveys on (Settings > Tickets), every top-level
//! ticket resolved from then on emails its first contact a link to rate the
//! help they got from 1 to 5, with an optional comment:
//!
//! 1. `send_due` runs with the auto-close check. It finds resolved tickets
//!    (or already closed) without a parent that have no survey yet, and emails the contact
//!    `<PORTAL_PUBLIC_URL>/s/<token>`, valid for LINK_DAYS.
//! 2. The contact opens it on the service portal without signing in:
//!    `GET /api/portal/survey/{token}` shows the ticket and any answer, and
//!    `PUT` saves a rating and comment. The answer can be changed until the
//!    link expires.
//! 3. Staff see the answer on the ticket (`GET /api/tickets/{id}/satisfaction`)
//!    and the totals in Reports (`reports.rs`).
//!
//! One survey per ticket: a reopened ticket that is resolved again isn't
//! asked a second time. Tokens are 32 random bytes; only their SHA-256 is
//! stored. The link only reaches the survey, never the ticket's notes.

use axum::{
    extract::{Path, State},
    routing::get,
    Json, Router,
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

/// How long a survey link works.
pub const LINK_DAYS: i64 = 14;
/// The longest comment, in characters.
pub const MAX_COMMENT: usize = 2000;

/// The link's address: the service portal's public URL and the token.
pub fn link(portal_url: &str, token: &str) -> String {
    format!("{}/s/{token}", portal_url.trim_end_matches('/'))
}

/// A survey to send: the ticket, its first contact with an email address.
#[derive(sqlx::FromRow)]
struct Due {
    ticket_id: i64,
    title: String,
    contact_id: i64,
    name: String,
    email: String,
}

/// Tickets to survey now: on, resolved since surveys were turned on, no
/// parent, no survey yet, and a contact with an email address.
async fn due(db: &sqlx::SqlitePool) -> AppResult<Vec<Due>> {
    Ok(sqlx::query_as(
        "SELECT t.id AS ticket_id, t.title, c.id AS contact_id, c.name, c.email
         FROM tickets t JOIN ticket_settings s ON s.id = 1
         JOIN contacts c ON c.id = (
             SELECT tc.contact_id FROM ticket_contacts tc JOIN contacts c2 ON c2.id = tc.contact_id
             WHERE tc.ticket_id = t.id AND c2.email IS NOT NULL AND c2.email <> ''
             ORDER BY tc.position, tc.rowid LIMIT 1)
         WHERE s.survey_enabled = 1 AND s.survey_since IS NOT NULL
           AND t.status IN ('resolved', 'closed') AND t.parent_id IS NULL AND t.resolved_at >= s.survey_since
           AND NOT EXISTS (SELECT 1 FROM satisfaction_surveys v WHERE v.ticket_id = t.id)
         ORDER BY t.id",
    )
    .fetch_all(db)
    .await?)
}

/// Makes a survey for a ticket; returns (token, expires_at).
pub async fn create(db: &sqlx::SqlitePool, ticket: i64, contact: i64) -> AppResult<(String, String)> {
    let token = random_token(32);
    let expires: String = sqlx::query_scalar(
        "INSERT INTO satisfaction_surveys (ticket_id, contact_id, token_hash, expires_at)
         VALUES (?, ?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?)) RETURNING expires_at",
    )
    .bind(ticket)
    .bind(contact)
    .bind(token_hash(&token))
    .bind(format!("+{LINK_DAYS} days"))
    .fetch_one(db)
    .await?;
    Ok((token, expires))
}

/// The survey email: (subject, plain text, HTML).
fn email_text(name: &str, tid: &str, title: &str, url: &str, expires_at: &str) -> (String, String, String) {
    let subject = format!("[{tid}] How did we do? {title}");
    let plain = format!(
        "Hello {name},\n\nWe've resolved {tid} ({title}). How happy are you with the help you got?\n\n\
         Rate it from 1 to 5 here, with a comment if you like:\n\n{url}\n\n\
         The link works until {expires_at}.\n\n--\nReference: {tid}\n"
    );
    let html = format!(
        "<p>Hello {n},</p><p>We've resolved {tid} ({t}). How happy are you with the help you got?</p>\
         <p><a href=\"{u}\">Rate it from 1 to 5</a>, with a comment if you like.</p>\
         <p>The link works until {e}.</p><p style=\"color:#888\">Reference: {tid}</p>",
        n = notes::escape_html(name),
        t = notes::escape_html(title),
        u = notes::escape_html(url),
        e = notes::escape_html(expires_at),
    );
    (subject, plain, html)
}

/// Emails every survey that is due. Returns how many were sent. Does
/// nothing without a portal address; a failed email is retried next time.
pub async fn send_due(state: &AppState) -> AppResult<usize> {
    let Some(portal) = state.config.portal_public_url.clone() else { return Ok(0) };
    let mut sent = 0;
    for d in due(&state.db).await? {
        let Ok(addr) = d.email.parse::<lettre::Address>() else { continue };
        let (token, expires_at) = create(&state.db, d.ticket_id, d.contact_id).await?;
        let tid = tickets::format_id(d.ticket_id);
        let (subject, body, html) = email_text(&d.name, &tid, &d.title, &link(&portal, &token), &expires_at);
        let email = crate::smtp::Email {
            to: vec![lettre::message::Mailbox::new(Some(d.name.clone()), addr.clone())],
            subject,
            body,
            html: Some(html),
            inline: vec![],
            files: Vec::new(),
        };
        if let Err(e) = crate::smtp::send(state, email).await {
            // Try again at the next check.
            sqlx::query("DELETE FROM satisfaction_surveys WHERE ticket_id = ?").bind(d.ticket_id).execute(&state.db).await?;
            tracing::warn!("satisfaction survey for {tid} not sent: {}", crate::smtp::error_chain(&e));
            // The mail server is likely down for the others too.
            break;
        }
        sqlx::query("INSERT INTO ticket_notes (ticket_id, author_label, body, is_public) VALUES (?, 'OneTicket', ?, 0)")
            .bind(d.ticket_id)
            .bind(format!("Sent a satisfaction survey to {} <{addr}>, open until {expires_at}.", d.name))
            .execute(&state.db)
            .await?;
        sent += 1;
    }
    if sent > 0 {
        tracing::info!("sent {sent} satisfaction survey(s)");
        state.live.tickets_changed();
    }
    Ok(sent)
}

/// A survey as the contact sees it.
#[derive(Serialize, sqlx::FromRow)]
pub struct PublicSurvey {
    #[sqlx(skip)]
    pub ticket: String,
    #[serde(skip)]
    pub ticket_id: i64,
    pub title: String,
    pub rating: Option<i64>,
    pub comment: Option<String>,
    pub expires_at: String,
}

/// The survey a token opens, if it is valid and not expired.
async fn by_token(db: &sqlx::SqlitePool, token: &str) -> AppResult<PublicSurvey> {
    let s: Option<PublicSurvey> = sqlx::query_as(
        "SELECT v.ticket_id, t.title, v.rating, v.comment, v.expires_at
         FROM satisfaction_surveys v JOIN tickets t ON t.id = v.ticket_id
         WHERE v.token_hash = ? AND v.expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
    )
    .bind(token_hash(token))
    .fetch_optional(db)
    .await?;
    let mut s = s.ok_or(AppError::NotFound)?;
    s.ticket = tickets::format_id(s.ticket_id);
    Ok(s)
}

#[derive(Deserialize)]
pub struct Answer {
    pub rating: i64,
    #[serde(default)]
    pub comment: Option<String>,
}

/// Saves a contact's answer to the survey a token opens.
pub async fn answer(db: &sqlx::SqlitePool, token: &str, a: &Answer) -> AppResult<PublicSurvey> {
    if !(1..=5).contains(&a.rating) {
        return Err(AppError::BadRequest("the rating must be 1 to 5".into()));
    }
    let comment = a.comment.as_deref().map(str::trim).filter(|c| !c.is_empty());
    if comment.is_some_and(|c| c.chars().count() > MAX_COMMENT) {
        return Err(AppError::BadRequest(format!("the comment can be at most {MAX_COMMENT} characters")));
    }
    let s = by_token(db, token).await?;
    sqlx::query(
        "UPDATE satisfaction_surveys SET rating = ?, comment = ?, answered_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE ticket_id = ?",
    )
    .bind(a.rating)
    .bind(comment)
    .bind(s.ticket_id)
    .execute(db)
    .await?;
    by_token(db, token).await
}

/// GET /api/portal/survey/{token} (no sign-in).
async fn portal_get(State(state): State<AppState>, Path(token): Path<String>) -> AppResult<Json<PublicSurvey>> {
    Ok(Json(by_token(&state.db, &token).await?))
}

/// PUT /api/portal/survey/{token} (no sign-in): `{rating, comment}`.
async fn portal_put(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(a): Json<Answer>,
) -> AppResult<Json<PublicSurvey>> {
    let s = answer(&state.db, &token, &a).await?;
    state.live.tickets_changed();
    Ok(Json(s))
}

/// For portal.rs: `/api/portal/survey`.
pub fn portal_router() -> Router<AppState> {
    Router::new().route("/{token}", get(portal_get).put(portal_put))
}

/// A ticket's survey as staff see it.
#[derive(Serialize, sqlx::FromRow)]
pub struct StaffSurvey {
    pub contact: Option<String>,
    pub sent_at: String,
    pub expires_at: String,
    pub rating: Option<i64>,
    pub comment: Option<String>,
    pub answered_at: Option<String>,
}

/// GET /api/tickets/{id}/satisfaction (staff): the survey, or null if none
/// was sent.
async fn staff_get(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Option<StaffSurvey>>> {
    let ticket = notes::ticket_id(&state, &id).await?;
    Ok(Json(
        sqlx::query_as(
            "SELECT c.name AS contact, v.sent_at, v.expires_at, v.rating, v.comment, v.answered_at
             FROM satisfaction_surveys v LEFT JOIN contacts c ON c.id = v.contact_id WHERE v.ticket_id = ?",
        )
        .bind(ticket)
        .fetch_optional(&state.db)
        .await?,
    ))
}

/// For tickets.rs: `/api/tickets/{id}/satisfaction`.
pub fn ticket_route() -> axum::routing::MethodRouter<AppState> {
    get(staff_get)
}

/// Survey totals for Reports.
#[derive(Serialize, Default)]
pub struct Stats {
    /// Surveys sent in the period.
    pub sent: i64,
    /// Surveys answered in the period.
    pub answered: i64,
    pub average: Option<f64>,
    /// How many answers gave 1, 2, 3, 4 and 5.
    pub counts: [i64; 5],
    /// The latest answers with a comment, newest first.
    pub comments: Vec<Comment>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Comment {
    #[sqlx(skip)]
    pub ticket: String,
    #[serde(skip)]
    pub ticket_id: i64,
    pub title: String,
    pub rating: i64,
    pub comment: String,
    pub answered_at: String,
}

/// Totals for surveys sent / answered in `[start, end)` (UTC timestamps).
pub async fn stats(db: &sqlx::SqlitePool, start: &str, end: &str) -> AppResult<Stats> {
    let sent: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM satisfaction_surveys WHERE sent_at >= ? AND sent_at < ?")
        .bind(start)
        .bind(end)
        .fetch_one(db)
        .await?;
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT rating, COUNT(*) FROM satisfaction_surveys
         WHERE rating IS NOT NULL AND answered_at >= ? AND answered_at < ? GROUP BY rating",
    )
    .bind(start)
    .bind(end)
    .fetch_all(db)
    .await?;
    let mut counts = [0; 5];
    for (r, n) in rows {
        counts[(r - 1) as usize] = n;
    }
    let answered: i64 = counts.iter().sum();
    let total: i64 = counts.iter().enumerate().map(|(i, n)| (i as i64 + 1) * n).sum();
    let average = (answered > 0).then(|| total as f64 / answered as f64);
    let mut comments: Vec<Comment> = sqlx::query_as(
        "SELECT v.ticket_id, t.title, v.rating, v.comment, v.answered_at
         FROM satisfaction_surveys v JOIN tickets t ON t.id = v.ticket_id
         WHERE v.comment IS NOT NULL AND v.answered_at >= ? AND v.answered_at < ?
         ORDER BY v.answered_at DESC LIMIT 50",
    )
    .bind(start)
    .bind(end)
    .fetch_all(db)
    .await?;
    for c in &mut comments {
        c.ticket = tickets::format_id(c.ticket_id);
    }
    Ok(Stats { sent, answered, average, counts, comments })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn db() -> sqlx::SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    async fn ticket(db: &sqlx::SqlitePool, parent: Option<i64>, email: Option<&str>) -> i64 {
        let t = sqlx::query("INSERT INTO tickets (title, parent_id) VALUES ('Printer', ?)")
            .bind(parent)
            .execute(db)
            .await
            .unwrap()
            .last_insert_rowid();
        // Emails are unique: tickets for the same address share a contact.
        let c: i64 = sqlx::query_scalar(
            "INSERT INTO contacts (name, email) VALUES ('Ann', ?) ON CONFLICT(email) DO UPDATE SET name = name RETURNING id",
        )
        .bind(email)
        .fetch_one(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO ticket_contacts (ticket_id, contact_id) VALUES (?, ?)").bind(t).bind(c).execute(db).await.unwrap();
        t
    }

    async fn resolve(db: &sqlx::SqlitePool, t: i64) {
        sqlx::query("UPDATE tickets SET status = 'resolved' WHERE id = ?").bind(t).execute(db).await.unwrap();
    }

    async fn turn_on(db: &sqlx::SqlitePool) {
        sqlx::query("UPDATE ticket_settings SET survey_enabled = 1, survey_since = '2000-01-01T00:00:00Z'")
            .execute(db)
            .await
            .unwrap();
    }

    fn ids(d: Vec<Due>) -> Vec<i64> {
        d.into_iter().map(|d| d.ticket_id).collect()
    }

    #[test]
    fn links_point_at_the_portal() {
        assert_eq!(link("https://help.example.com/", "abc"), "https://help.example.com/s/abc");
    }

    #[test]
    fn emails_are_escaped() {
        let (subject, plain, html) = email_text("<Ann>", "TICK00001", "a & b", "https://x/s/t", "2027-01-01");
        assert_eq!(subject, "[TICK00001] How did we do? a & b");
        assert!(plain.contains("https://x/s/t"));
        assert!(html.contains("&lt;Ann&gt;") && html.contains("a &amp; b"));
    }

    #[tokio::test]
    async fn only_resolved_top_level_tickets_with_an_email_once_on() {
        let db = db().await;
        let parent = ticket(&db, None, Some("ann@example.com")).await;
        let child = ticket(&db, Some(parent), Some("ann@example.com")).await;
        let no_email = ticket(&db, None, None).await;
        let open = ticket(&db, None, Some("bob@example.com")).await;
        for t in [parent, child, no_email] {
            resolve(&db, t).await;
        }
        assert!(due(&db).await.unwrap().is_empty(), "off by default");
        turn_on(&db).await;
        assert_eq!(ids(due(&db).await.unwrap()), vec![parent]);
        create(&db, parent, 1).await.unwrap();
        assert!(due(&db).await.unwrap().is_empty(), "one survey per ticket");
        // Reopened and resolved again: not asked twice.
        sqlx::query("UPDATE tickets SET status = 'open' WHERE id = ?").bind(parent).execute(&db).await.unwrap();
        resolve(&db, parent).await;
        assert!(due(&db).await.unwrap().is_empty());
        let _ = open;
    }

    #[tokio::test]
    async fn tickets_resolved_before_surveys_were_on_are_not_asked() {
        let db = db().await;
        let t = ticket(&db, None, Some("ann@example.com")).await;
        resolve(&db, t).await;
        sqlx::query("UPDATE ticket_settings SET survey_enabled = 1, survey_since = '2999-01-01T00:00:00Z'")
            .execute(&db)
            .await
            .unwrap();
        assert!(due(&db).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn answers_can_be_changed_until_the_link_expires() {
        let db = db().await;
        let t = ticket(&db, None, Some("ann@example.com")).await;
        let (token, _) = create(&db, t, 1).await.unwrap();
        let s = by_token(&db, &token).await.unwrap();
        assert_eq!((s.ticket.as_str(), s.rating), ("TICK00001", None));
        let a = |rating, comment: &str| Answer { rating, comment: Some(comment.into()) };
        assert!(matches!(answer(&db, &token, &a(0, "")).await, Err(AppError::BadRequest(_))));
        assert!(matches!(answer(&db, &token, &a(6, "")).await, Err(AppError::BadRequest(_))));
        let long = "x".repeat(MAX_COMMENT + 1);
        assert!(matches!(answer(&db, &token, &a(3, &long)).await, Err(AppError::BadRequest(_))));
        let s = answer(&db, &token, &a(2, "  slow  ")).await.unwrap();
        assert_eq!((s.rating, s.comment.as_deref()), (Some(2), Some("slow")));
        let s = answer(&db, &token, &a(5, "  ")).await.unwrap();
        assert_eq!((s.rating, s.comment), (Some(5), None), "a blank comment clears it");
        assert!(matches!(by_token(&db, "wrong").await, Err(AppError::NotFound)));
        sqlx::query("UPDATE satisfaction_surveys SET expires_at = '2000-01-01T00:00:00Z'").execute(&db).await.unwrap();
        assert!(matches!(by_token(&db, &token).await, Err(AppError::NotFound)));
        assert!(matches!(answer(&db, &token, &a(4, "")).await, Err(AppError::NotFound)));
    }

    #[tokio::test]
    async fn stats_count_the_period() {
        let db = db().await;
        for (rating, comment) in [(5, Some("great")), (4, None), (2, Some("slow"))] {
            let t = ticket(&db, None, Some("ann@example.com")).await;
            let (token, _) = create(&db, t, 1).await.unwrap();
            answer(&db, &token, &Answer { rating, comment: comment.map(Into::into) }).await.unwrap();
        }
        let t = ticket(&db, None, Some("ann@example.com")).await;
        create(&db, t, 1).await.unwrap();
        let s = stats(&db, "2000-01-01T00:00:00Z", "2999-01-01T00:00:00Z").await.unwrap();
        assert_eq!((s.sent, s.answered, s.counts), (4, 3, [0, 1, 0, 1, 1]));
        assert!((s.average.unwrap() - 11.0 / 3.0).abs() < 1e-9);
        assert_eq!(s.comments.len(), 2);
        let none = stats(&db, "2000-01-01T00:00:00Z", "2000-01-02T00:00:00Z").await.unwrap();
        assert_eq!((none.sent, none.answered, none.average), (0, 0, None));
    }
}
