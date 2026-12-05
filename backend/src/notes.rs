//! Notes on a ticket. Internal notes are for resolvers only. Public notes are
//! also emailed to the ticket's contacts (the affected users / callers),
//! wrapped in the greeting and signature admins set in Settings. With
//! `PORTAL_PUBLIC_URL` set, each contact gets their own email with a
//! single-use access link (contact_access.rs) to see the ticket and reply;
//! otherwise one email goes to all of them. The note's files are attached.
//!
//! Note bodies are markdown. Emails carry the markdown as the plain-text part
//! and a rendered, sanitised copy as the HTML part, with any pasted images
//! attached inline.
//!
//! Sending never blocks saving: the note is stored first, the email goes out
//! in the background, and the note records whether it was sent, failed or
//! skipped (and why), so the UI can show it.

use axum::{
    extract::{Path, State},
    routing::get,
    Json, Router,
};
use lettre::message::Mailbox;
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    images, smtp,
    tickets::{format_id, parse_id},
    users::require_admin,
    AppState,
};

#[derive(Serialize, sqlx::FromRow)]
pub struct Note {
    pub id: i64,
    /// The author's display name or username, or e.g. "Health check" for a
    /// note OneTicket wrote; None if the account was deleted.
    pub author: Option<String>,
    pub body: String,
    pub is_public: bool,
    /// None for internal notes; otherwise pending, sent, failed or skipped.
    pub email_status: Option<String>,
    pub email_to: Option<String>,
    pub email_error: Option<String>,
    pub created_at: String,
}

const SELECT: &str = "
    SELECT n.id, COALESCE(u.display_name, u.username, n.author_label) AS author, n.body, n.is_public,
           n.email_status, n.email_to, n.email_error, n.created_at
    FROM ticket_notes n
    LEFT JOIN users u ON u.id = n.author_id";

async fn fetch(state: &AppState, id: i64) -> AppResult<Note> {
    sqlx::query_as(&format!("{SELECT} WHERE n.id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)
}

/// The ticket's database id, or 404 if it doesn't exist.
pub(crate) async fn ticket_id(state: &AppState, s: &str) -> AppResult<i64> {
    let id = parse_id(s).ok_or(AppError::NotFound)?;
    let found: Option<i64> =
        sqlx::query_scalar("SELECT id FROM tickets WHERE id = ?").bind(id).fetch_optional(&state.db).await?;
    found.ok_or(AppError::NotFound)
}

pub async fn list(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<Note>>> {
    let id = ticket_id(&state, &id).await?;
    let notes =
        sqlx::query_as(&format!("{SELECT} WHERE n.ticket_id = ? ORDER BY n.id")).bind(id).fetch_all(&state.db).await?;
    Ok(Json(notes))
}

#[derive(Deserialize)]
pub struct NewNote {
    pub body: String,
    #[serde(default)]
    pub is_public: bool,
    /// Files the author uploaded to the ticket without a note, to put on
    /// this note (and its email).
    #[serde(default)]
    pub attachment_ids: Vec<i64>,
}

/// The most file data one email carries; files past it are left out and
/// named on the note.
const EMAIL_FILES_MAX: usize = 20 * 1024 * 1024;

/// Who a public note on this ticket goes to, and its subject line. Err holds the reason it can't be sent, which is
/// recorded on the note.
struct Recipients {
    /// For `{name}` in the greeting: "Ann", "Ann and Bob", "Ann, Bob and Cy".
    names: String,
    mailboxes: Vec<Mailbox>,
    /// Each contact emailed: (contact id, name, mailbox).
    contacts: Vec<(i64, String, Mailbox)>,
    subject: String,
    /// Contacts left out (no or a bad address), recorded on the note.
    left_out: Option<String>,
}

impl Recipients {
    /// The addresses, as stored on the note.
    fn to(&self) -> String {
        self.mailboxes.iter().map(|m| m.email.to_string()).collect::<Vec<_>>().join(", ")
    }
}

/// "Ann", "Ann and Bob", "Ann, Bob and Cy".
pub fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

async fn recipients(state: &AppState, ticket_id: i64) -> AppResult<Result<Recipients, (Option<String>, String)>> {
    let title: String =
        sqlx::query_scalar("SELECT title FROM tickets WHERE id = ?").bind(ticket_id).fetch_one(&state.db).await?;
    let contacts: Vec<(i64, String, Option<String>)> = sqlx::query_as(
        "SELECT c.id, c.name, c.email FROM ticket_contacts tc JOIN contacts c ON c.id = tc.contact_id
         WHERE tc.ticket_id = ? ORDER BY tc.position, c.id",
    )
    .bind(ticket_id)
    .fetch_all(&state.db)
    .await?;
    if contacts.is_empty() {
        return Ok(Err((None, "the ticket has no contact".into())));
    }
    let (mut names, mut mailboxes, mut problems, mut each) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (cid, name, email) in contacts {
        match email.as_deref().map(|e| (e, e.parse::<lettre::Address>())) {
            None => problems.push(format!("{name} has no email address")),
            Some((e, Err(_))) => problems.push(format!("'{e}' is not a valid email address")),
            Some((_, Ok(addr))) => {
                let mailbox = Mailbox::new(Some(name.clone()), addr);
                each.push((cid, name.clone(), mailbox.clone()));
                mailboxes.push(mailbox);
                names.push(name);
            }
        }
    }
    let left_out = (!problems.is_empty()).then(|| problems.join("; "));
    if mailboxes.is_empty() {
        return Ok(Err((None, left_out.unwrap_or_default())));
    }
    let r = Recipients {
        names: join_names(&names),
        mailboxes,
        contacts: each,
        subject: format!("Update on {}: {}", format_id(ticket_id), title),
        left_out,
    };
    if !smtp::load(&state.db).await?.enabled {
        return Ok(Err((Some(r.to()), "sending email is turned off in Settings".into())));
    }
    Ok(Ok(r))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<NewNote>,
) -> AppResult<Json<Note>> {
    let tid = ticket_id(&state, &id).await?;
    crate::tickets::ensure_not_closed(&state.db, tid).await?;
    let body = req.body.trim();
    if body.is_empty() {
        return Err(AppError::BadRequest("the note is empty".into()));
    }

    // Work out the email first so the note is stored with its starting status.
    let (status, to, error, send) = if !req.is_public {
        (None, None, None, None)
    } else {
        match recipients(&state, tid).await? {
            Ok(r) => (Some("pending"), Some(r.to()), r.left_out.clone(), Some(r)),
            Err((to, why)) => (Some("skipped"), to, Some(why), None),
        }
    };

    let mut tx = state.db.begin().await?;
    let note_id = sqlx::query(
        "INSERT INTO ticket_notes (ticket_id, author_id, body, is_public, email_status, email_to, email_error)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(tid)
    .bind(me.id)
    .bind(body)
    .bind(req.is_public)
    .bind(status)
    .bind(&to)
    .bind(&error)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    sqlx::query("UPDATE tickets SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
        .bind(tid)
        .execute(&mut *tx)
        .await?;
    crate::attachments::claim(&mut tx, tid, note_id, me.id, &req.attachment_ids).await?;
    tx.commit().await?;
    let mentions = crate::watchers::mentioned_users(&state.db, body).await?;
    crate::watchers::notify_note(&state, tid, &me, body, mentions);

    if let Some(r) = send {
        let state = state.clone();
        let body = body.to_string();
        tokio::spawn(async move { deliver(state, note_id, tid, r, body).await });
    }
    Ok(Json(fetch(&state, note_id).await?))
}

/// Sends a public note and records the outcome on it.
async fn deliver(state: AppState, note_id: i64, ticket_id: i64, r: Recipients, body: String) {
    // Kept on the note after a successful send, so the UI shows who missed out.
    let mut remarks: Vec<String> = r.left_out.iter().cloned().collect();
    let outcome = async {
        let s = load_settings(&state.db).await.map_err(|e| anyhow::anyhow!("{e}"))?;
        let (html_body, tokens) = markdown_html(&body);
        let (files, too_big) = crate::attachments::for_email(&state.db, note_id, EMAIL_FILES_MAX)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if !too_big.is_empty() {
            remarks.push(format!("too large to attach: {}", too_big.join(", ")));
        }
        let email = |to: Vec<Mailbox>, names: &str, link: Option<&str>| -> anyhow::Result<smtp::Email> {
            let greeting = s.greeting.replace("{name}", names);
            Ok(smtp::Email {
                to,
                subject: r.subject.clone(),
                body: plain_email(&greeting, &body, &s.signature, ticket_id, link),
                html: Some(html_email(&greeting, &html_body, &s.signature, ticket_id, link)),
                inline: Vec::new(),
                files: Vec::new(),
            })
        };
        let Some(portal) = state.config.portal_public_url.clone() else {
            // No service portal to link to: one email, everyone in To.
            let mut e = email(r.mailboxes.clone(), &r.names, None)?;
            e.inline = inline_images(&state.db, tokens).await?;
            e.files = files;
            return smtp::send(&state, e).await;
        };
        // One email per contact, each with its own access link.
        let mut failed = Vec::new();
        for (cid, name, mailbox) in &r.contacts {
            let sent = async {
                let (token, _) = crate::contact_access::create_link(&state.db, ticket_id, *cid, None)
                    .await
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                let mut e = email(vec![mailbox.clone()], name, Some(&crate::contact_access::link(&portal, &token)))?;
                e.inline = inline_images(&state.db, tokens.clone()).await?;
                e.files = files.iter().map(|f| smtp::FileAttachment { filename: f.filename.clone(), content_type: f.content_type.clone(), data: f.data.clone() }).collect();
                let res = smtp::send(&state, e).await;
                if res.is_err() {
                    // An unsent link is no use to anyone.
                    let _ = sqlx::query("DELETE FROM contact_links WHERE token_hash = ?")
                        .bind(crate::auth::session::token_hash(&token))
                        .execute(&state.db)
                        .await;
                }
                res
            }
            .await;
            if let Err(e) = sent {
                failed.push(format!("{}: {}", mailbox.email, smtp::error_chain(&e)));
            }
        }
        match failed.len() {
            0 => Ok(()),
            n if n == r.contacts.len() => Err(anyhow::anyhow!(failed.join("; "))),
            _ => {
                remarks.push(format!("not sent to {}", failed.join("; ")));
                Ok(())
            }
        }
    }
    .await;

    let (status, error) = match outcome {
        Ok(()) => ("sent", (!remarks.is_empty()).then(|| remarks.join("; "))),
        Err(e) => {
            let reason = smtp::error_chain(&e);
            tracing::warn!(note_id, "public note email failed: {reason}");
            ("failed", Some(reason))
        }
    };
    let saved = sqlx::query("UPDATE ticket_notes SET email_status = ?, email_error = ? WHERE id = ?")
        .bind(status)
        .bind(error)
        .bind(note_id)
        .execute(&state.db)
        .await;
    if let Err(e) = saved {
        tracing::error!(note_id, "could not record email status: {e}");
    }
}

/// A send still `pending` at startup was cut off by a restart; it will never
/// finish, so mark it failed rather than leave the UI waiting on it.
pub async fn fail_interrupted_sends(db: &sqlx::SqlitePool) -> anyhow::Result<()> {
    let n = sqlx::query(
        "UPDATE ticket_notes SET email_status = 'failed',
            email_error = 'OneTicket restarted before the email was sent'
         WHERE email_status = 'pending'",
    )
    .execute(db)
    .await?
    .rows_affected();
    if n > 0 {
        tracing::warn!("marked {n} interrupted public note email(s) as failed");
    }
    Ok(())
}

/// The pasted images `markdown_html` found, loaded to send inline. An image
/// that no longer exists just shows as missing.
pub(crate) async fn inline_images(
    db: &sqlx::SqlitePool,
    tokens: Vec<String>,
) -> anyhow::Result<Vec<smtp::InlineImage>> {
    let mut inline = Vec::new();
    for token in tokens {
        if let Some(img) = images::load(db, &token).await.map_err(|e| anyhow::anyhow!("{e}"))? {
            inline.push(smtp::InlineImage { content_id: token, content_type: img.content_type, data: img.data });
        }
    }
    Ok(inline)
}

/// What the email says about the access link, if it has one.
fn link_text(link: &str) -> String {
    format!(
        "To see this ticket and reply, open {link} (it works once, within {} days).",
        crate::contact_access::LINK_DAYS
    )
}

fn plain_email(greeting: &str, body: &str, signature: &str, ticket_id: i64, link: Option<&str>) -> String {
    let link = link.map(|l| format!("{}\n\n", link_text(l))).unwrap_or_default();
    format!("{greeting}\n\n{body}\n\n{link}{signature}\n\n--\nReference: {}\n", format_id(ticket_id))
}

/// Escapes text for HTML element content and attribute values.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Escaped text as HTML paragraphs: blank lines split paragraphs and single
/// line breaks become <br>.
fn paragraphs(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    text.split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| format!("<p style=\"margin:0 0 16px\">{}</p>", escape_html(p).replace('\n', "<br>\n")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A note's markdown as sanitised HTML for an email, and the tokens of the
/// pasted images it shows. Those images are rewritten to `cid:<token>` so they
/// come from the email's inline parts. Raw HTML in the markdown is shown as
/// text, single line breaks are kept (as in the app), and the result is
/// cleaned with ammonia as a second line of defence.
pub(crate) fn markdown_html(markdown: &str) -> (String, Vec<String>) {
    use pulldown_cmark::{html, CowStr, Event, Options, Parser, Tag};

    let mut tokens = Vec::new();
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events = Parser::new_ext(markdown, opts).map(|ev| match ev {
        Event::Html(s) | Event::InlineHtml(s) => Event::Text(s),
        Event::SoftBreak => Event::HardBreak,
        Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
            let dest_url = match images::token_from_url(&dest_url) {
                Some(token) => {
                    if !tokens.iter().any(|t| t == token) {
                        tokens.push(token.to_string());
                    }
                    CowStr::from(format!("cid:{token}"))
                }
                None => dest_url,
            };
            Event::Start(Tag::Image { link_type, dest_url, title, id })
        }
        ev => ev,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    let clean = ammonia::Builder::default().add_url_schemes(["cid"]).clean(&out).to_string();
    (clean, tokens)
}

/// `body` is HTML, already sanitised by `markdown_html`.
fn html_email(greeting: &str, body: &str, signature: &str, ticket_id: i64, link: Option<&str>) -> String {
    let link = link
        .map(|l| {
            format!(
                r#"<p style="margin-top:20px"><a href="{href}" style="display:inline-block;padding:8px 14px;background:#2563eb;color:#ffffff;border-radius:6px;text-decoration:none">See this ticket and reply</a><br><span style="font-size:13px;color:#6b7280">The link works once, within {days} days.</span></p>"#,
                href = escape_html(l),
                days = crate::contact_access::LINK_DAYS,
            )
        })
        .unwrap_or_default();
    format!(
        r#"<!doctype html>
<html><head><style>img{{max-width:100%;height:auto}} pre{{white-space:pre-wrap}} table{{border-collapse:collapse}} th,td{{border:1px solid #e3e6eb;padding:4px 8px}}</style></head><body style="margin:0;padding:24px;background:#f6f7f9;font-family:system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;font-size:15px;line-height:1.5;color:#1d2330">
<div style="max-width:600px;margin:0 auto;background:#ffffff;border:1px solid #e3e6eb;border-radius:8px;padding:28px">
{greeting}
{body}
{link}
<div style="margin-top:24px;color:#4b5563">{signature}</div>
</div>
<p style="max-width:600px;margin:12px auto 0;font-size:12px;color:#6b7280;text-align:center">Reference: {id}</p>
</body></html>
"#,
        greeting = paragraphs(greeting),
        body = body,
        link = link,
        signature = escape_html(signature.trim()).replace('\n', "<br>\n"),
        id = format_id(ticket_id),
    )
}

// --- Settings: the greeting and signature ---

#[derive(Serialize, Deserialize, sqlx::FromRow)]
pub struct NoteEmailSettings {
    pub greeting: String,
    pub signature: String,
}

async fn load_settings(db: &sqlx::SqlitePool) -> AppResult<NoteEmailSettings> {
    Ok(sqlx::query_as("SELECT greeting, signature FROM note_email_settings WHERE id = 1").fetch_one(db).await?)
}

async fn get_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<NoteEmailSettings>> {
    require_admin(&me)?;
    Ok(Json(load_settings(&state.db).await?))
}

async fn put_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<NoteEmailSettings>,
) -> AppResult<Json<NoteEmailSettings>> {
    require_admin(&me)?;
    sqlx::query(
        "UPDATE note_email_settings SET greeting = ?, signature = ?,
            updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = 1",
    )
    .bind(req.greeting.trim())
    .bind(req.signature.trim())
    .execute(&state.db)
    .await?;
    Ok(Json(load_settings(&state.db).await?))
}

/// Mounted at /api/note-email (admin).
pub fn settings_router() -> Router<AppState> {
    Router::new().route("/", get(get_settings).put(put_settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_names_for_the_greeting() {
        let n = |v: &[&str]| join_names(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(n(&[]), "");
        assert_eq!(n(&["Ann"]), "Ann");
        assert_eq!(n(&["Ann", "Bob"]), "Ann and Bob");
        assert_eq!(n(&["Ann", "Bob", "Cy"]), "Ann, Bob and Cy");
    }

    #[test]
    fn escapes_html() {
        assert_eq!(escape_html(r#"<b>"Tom" & 'Jo'</b>"#), "&lt;b&gt;&quot;Tom&quot; &amp; &#39;Jo&#39;&lt;/b&gt;");
    }

    #[test]
    fn html_email_wraps_greeting_body_and_signature() {
        let (body, _) = markdown_html("Fixed.");
        let html = html_email("Hello <Ann>,", &body, "Bye", 7, None);
        assert!(html.contains("Hello &lt;Ann&gt;,"));
        assert!(html.contains("<p>Fixed.</p>"));
        assert!(html.contains("Reference: TICK00007"));
    }

    #[test]
    fn renders_markdown() {
        let (html, _) = markdown_html("**bold** and *it*\nline two\n\n- a\n- b\n\n`code`");
        assert!(html.contains("<strong>bold</strong> and <em>it</em><br>\nline two"));
        assert!(html.contains("<li>a</li>"));
        assert!(html.contains("<code>code</code>"));
    }

    #[test]
    fn raw_html_and_scripts_are_not_passed_through() {
        let (html, _) =
            markdown_html("<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n[x](javascript:alert(1))");
        assert!(!html.contains("<script"));
        assert!(!html.contains("<img"));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn pasted_images_become_inline_parts() {
        let token = "0123456789abcdef0123456789abcdef";
        let md = format!(
            "see ![shot](/api/images/{token}) and again ![x](/api/images/{token}) ![ext](https://example.com/a.png)"
        );
        let (html, tokens) = markdown_html(&md);
        assert_eq!(tokens, vec![token.to_string()]);
        assert!(html.contains(&format!("src=\"cid:{token}\"")));
        assert!(html.contains("src=\"https://example.com/a.png\""));
    }

    #[test]
    fn plain_email_has_greeting_body_and_signature() {
        assert_eq!(
            plain_email("Hi Ann,", "Fixed.", "Cheers", 3, None),
            "Hi Ann,\n\nFixed.\n\nCheers\n\n--\nReference: TICK00003\n"
        );
    }

    #[test]
    fn access_link_is_in_both_parts() {
        let link = "https://portal.example/c/abc";
        let plain = plain_email("Hi Ann,", "Fixed.", "Cheers", 3, Some(link));
        assert!(plain.contains("open https://portal.example/c/abc (it works once, within 7 days)."));
        assert!(plain.find(link).unwrap() < plain.find("Cheers").unwrap());
        let html = html_email("Hi Ann,", "<p>Fixed.</p>", "Cheers", 3, Some("https://p/c/a\"x"));
        assert!(html.contains(r#"href="https://p/c/a&quot;x""#));
        assert!(!html_email("Hi", "b", "s", 3, None).contains("See this ticket"));
    }
}
