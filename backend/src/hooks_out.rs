//! Outgoing webhooks (migration 0046): ticket events posted to Slack,
//! Discord, ntfy or any URL as JSON.
//!
//! Events: a ticket is **created**, **assigned** (its group or assignee
//! changes), changes **status**, or is due soon / overdue (**sla_warning**,
//! **sla_breached**). The first three are read from `ticket_events` (the
//! ticket history), so every way a ticket changes (the UI, bulk edit, the
//! portal, email in, health checks, resolve rules) is covered; the SLA ones
//! come from sla.rs. Each webhook picks its events and can be limited to a
//! group and a priority.
//!
//! Delivery happens in the background, with up to three tries; each
//! webhook records its last result. URLs and signing secrets are encrypted
//! and write-only, since Slack and Discord URLs are secrets themselves.

use std::time::Duration;

use axum::{
    extract::{Path, State},
    routing::{get, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    tickets::format_id,
    users::require_admin,
    AppState,
};

pub const EVENTS: [&str; 5] = ["created", "assigned", "status", "sla_warning", "sla_breached"];
/// How often the dispatcher reads new ticket history.
const TICK: Duration = Duration::from_secs(5);
/// Waits before the second and third try.
const RETRIES: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(30)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum Format {
    Json,
    Slack,
    Discord,
    Ntfy,
}

#[derive(sqlx::FromRow)]
struct Hook {
    id: i64,
    name: String,
    enabled: bool,
    format: Format,
    url_enc: String,
    url_hint: String,
    secret_enc: Option<String>,
    events: String,
    group_id: Option<i64>,
    max_priority: Option<i64>,
    last_sent_at: Option<String>,
    last_status: Option<String>,
    last_error: Option<String>,
}

const SELECT: &str = "SELECT id, name, enabled, format, url_enc, url_hint, secret_enc, events, group_id, max_priority,
    last_sent_at, last_status, last_error FROM outgoing_webhooks";

/// What the admin API returns: never the URL or the secret.
#[derive(Serialize)]
pub struct HookView {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    pub format: Format,
    pub url_hint: String,
    pub has_secret: bool,
    pub events: Vec<String>,
    pub group_id: Option<i64>,
    pub max_priority: Option<i64>,
    pub last_sent_at: Option<String>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
}

impl From<Hook> for HookView {
    fn from(h: Hook) -> Self {
        HookView {
            id: h.id,
            name: h.name,
            enabled: h.enabled,
            format: h.format,
            url_hint: h.url_hint,
            has_secret: h.secret_enc.is_some(),
            events: split_events(&h.events),
            group_id: h.group_id,
            max_priority: h.max_priority,
            last_sent_at: h.last_sent_at,
            last_status: h.last_status,
            last_error: h.last_error,
        }
    }
}

fn split_events(s: &str) -> Vec<String> {
    s.split(',').filter(|e| !e.is_empty()).map(String::from).collect()
}

#[derive(Deserialize)]
pub struct HookInput {
    pub name: String,
    pub enabled: bool,
    pub format: Format,
    /// Required when adding; empty or absent keeps the stored one.
    pub url: Option<String>,
    /// JSON format only. Empty or absent keeps it; `clear_secret` removes it.
    pub secret: Option<String>,
    #[serde(default)]
    pub clear_secret: bool,
    pub events: Vec<String>,
    pub group_id: Option<i64>,
    pub max_priority: Option<i64>,
}

/// An http(s) URL and what to show for it ("https://hooks.slack.com").
pub fn check_url(raw: &str) -> AppResult<(String, String)> {
    let raw = raw.trim();
    let url = url::Url::parse(raw).map_err(|_| AppError::BadRequest("the URL isn't valid".into()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::BadRequest("the URL must start with http:// or https://".into()));
    }
    let host = url.host_str().ok_or_else(|| AppError::BadRequest("the URL has no host".into()))?;
    let hint = match url.port() {
        Some(p) => format!("{}://{host}:{p}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    };
    Ok((raw.to_string(), hint))
}

async fn one(db: &sqlx::SqlitePool, id: i64) -> AppResult<Hook> {
    sqlx::query_as(&format!("{SELECT} WHERE id = ?")).bind(id).fetch_optional(db).await?.ok_or(AppError::NotFound)
}

/// Validates the input; returns (name, events) cleaned.
async fn check_input(state: &AppState, req: &HookInput) -> AppResult<(String, String)> {
    let name = req.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::BadRequest("a name of up to 100 characters is required".into()));
    }
    if req.events.is_empty() {
        return Err(AppError::BadRequest("pick at least one event".into()));
    }
    if let Some(e) = req.events.iter().find(|e| !EVENTS.contains(&e.as_str())) {
        return Err(AppError::BadRequest(format!("unknown event '{e}'")));
    }
    if req.max_priority.is_some_and(|p| !(1..=4).contains(&p)) {
        return Err(AppError::BadRequest("priority must be 1 to 4".into()));
    }
    if let Some(g) = req.group_id {
        let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM groups WHERE id = ?)").bind(g).fetch_one(&state.db).await?;
        if !ok {
            return Err(AppError::BadRequest("that group doesn't exist".into()));
        }
    }
    let events = EVENTS.iter().filter(|e| req.events.iter().any(|r| r == *e)).copied().collect::<Vec<_>>().join(",");
    Ok((name, events))
}

/// GET /api/outgoing-webhooks (admin)
async fn list(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<HookView>>> {
    require_admin(&me)?;
    let hooks: Vec<Hook> = sqlx::query_as(&format!("{SELECT} ORDER BY name, id")).fetch_all(&state.db).await?;
    Ok(Json(hooks.into_iter().map(Into::into).collect()))
}

/// POST /api/outgoing-webhooks (admin)
async fn create(State(state): State<AppState>, CurrentUser(me): CurrentUser, Json(req): Json<HookInput>) -> AppResult<Json<HookView>> {
    require_admin(&me)?;
    let (name, events) = check_input(&state, &req).await?;
    let (url, hint) = check_url(req.url.as_deref().unwrap_or(""))?;
    let secret = match req.secret.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if req.format == Format::Json => Some(state.secrets.encrypt(s)?),
        _ => None,
    };
    let id = sqlx::query(
        "INSERT INTO outgoing_webhooks (name, enabled, format, url_enc, url_hint, secret_enc, events, group_id, max_priority)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(req.enabled)
    .bind(req.format)
    .bind(state.secrets.encrypt(&url)?)
    .bind(&hint)
    .bind(secret)
    .bind(&events)
    .bind(req.group_id)
    .bind(req.max_priority)
    .execute(&state.db)
    .await?
    .last_insert_rowid();
    tracing::info!(admin = %me.username, "outgoing webhook '{name}' added");
    Ok(Json(one(&state.db, id).await?.into()))
}

/// PUT /api/outgoing-webhooks/{id} (admin)
async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<HookInput>,
) -> AppResult<Json<HookView>> {
    require_admin(&me)?;
    let current = one(&state.db, id).await?;
    let (name, events) = check_input(&state, &req).await?;
    let (url_enc, hint) = match req.url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => {
            let (url, hint) = check_url(u)?;
            (state.secrets.encrypt(&url)?, hint)
        }
        None => (current.url_enc, current.url_hint),
    };
    let secret = if req.format != Format::Json || req.clear_secret {
        None
    } else {
        match req.secret.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => Some(state.secrets.encrypt(s)?),
            None => current.secret_enc,
        }
    };
    sqlx::query(
        "UPDATE outgoing_webhooks SET name = ?, enabled = ?, format = ?, url_enc = ?, url_hint = ?, secret_enc = ?,
            events = ?, group_id = ?, max_priority = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(req.enabled)
    .bind(req.format)
    .bind(url_enc)
    .bind(hint)
    .bind(secret)
    .bind(&events)
    .bind(req.group_id)
    .bind(req.max_priority)
    .bind(id)
    .execute(&state.db)
    .await?;
    tracing::info!(admin = %me.username, "outgoing webhook '{name}' updated");
    Ok(Json(one(&state.db, id).await?.into()))
}

/// DELETE /api/outgoing-webhooks/{id} (admin)
async fn remove(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<()> {
    require_admin(&me)?;
    let n = sqlx::query("DELETE FROM outgoing_webhooks WHERE id = ?").bind(id).execute(&state.db).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

#[derive(Serialize)]
pub struct TestResult {
    pub ok: bool,
    pub status: Option<String>,
    pub error: Option<String>,
}

/// POST /api/outgoing-webhooks/{id}/test (admin): sends a made-up event
/// once, and records the result like any other.
async fn test(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<Json<TestResult>> {
    require_admin(&me)?;
    let hook = one(&state.db, id).await?;
    let event = Event {
        kind: "created",
        ticket: TicketInfo {
            id: 0,
            title: "Test from OneTicket: this webhook works".into(),
            status: "open".into(),
            priority: Some(3),
            group: Some("Service Desk".into()),
            assignee: None,
        },
        field: None,
        from: None,
        to: None,
        actor: Some(me.display_name.clone().filter(|n| !n.is_empty()).unwrap_or(me.username.clone())),
        test: true,
    };
    let r = send(&state, &hook, &event).await;
    record(&state.db, hook.id, &r).await;
    Ok(Json(match r {
        Ok(status) => TestResult { ok: true, status: Some(status), error: None },
        Err(e) => TestResult { ok: false, status: None, error: Some(e) },
    }))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", put(update).delete(remove))
        .route("/{id}/test", post(test))
}

/// Key rotation (OLD_SECRET_KEY): re-seals URLs and secrets under the new
/// key, as `smtp::rekey` does.
pub async fn rekey(db: &sqlx::SqlitePool, old: &crate::crypto::SecretBox, new: &crate::crypto::SecretBox) -> anyhow::Result<()> {
    let rows: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, url_enc, secret_enc FROM outgoing_webhooks").fetch_all(db).await?;
    let reseal = |sealed: &str| -> anyhow::Result<Option<String>> {
        if new.decrypt(sealed).is_ok() {
            return Ok(None);
        }
        let plain = old
            .decrypt(sealed)
            .map_err(|_| anyhow::anyhow!("an outgoing webhook secret opens with neither SECRET_KEY nor OLD_SECRET_KEY"))?;
        Ok(Some(new.encrypt(&plain)?))
    };
    for (id, url, secret) in rows {
        if let Some(u) = reseal(&url)? {
            sqlx::query("UPDATE outgoing_webhooks SET url_enc = ? WHERE id = ?").bind(u).bind(id).execute(db).await?;
        }
        if let Some(s) = secret.as_deref().map(reseal).transpose()?.flatten() {
            sqlx::query("UPDATE outgoing_webhooks SET secret_enc = ? WHERE id = ?").bind(s).bind(id).execute(db).await?;
        }
    }
    Ok(())
}

// --- Events ---

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TicketInfo {
    pub id: i64,
    pub title: String,
    pub status: String,
    pub priority: Option<i64>,
    pub group: Option<String>,
    pub assignee: Option<String>,
}

async fn ticket_info(db: &sqlx::SqlitePool, id: i64) -> sqlx::Result<Option<(TicketInfo, Option<i64>)>> {
    let row: Option<(i64, String, String, Option<i64>, Option<String>, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT t.id, t.title, t.status, t.priority, g.name, COALESCE(NULLIF(u.display_name, ''), u.username), t.assignment_group_id
         FROM tickets t LEFT JOIN groups g ON g.id = t.assignment_group_id LEFT JOIN users u ON u.id = t.assignee_id
         WHERE t.id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, title, status, priority, group, assignee, gid)| (TicketInfo { id, title, status, priority, group, assignee }, gid)))
}

#[derive(Debug, Clone)]
pub struct Event {
    /// One of EVENTS.
    pub kind: &'static str,
    pub ticket: TicketInfo,
    /// For `assigned`: "group" or "assignee".
    pub field: Option<&'static str>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub actor: Option<String>,
    /// Sent by "Send test".
    pub test: bool,
}

fn status_label(s: &str) -> String {
    match s {
        "in_progress" => "In progress".into(),
        s => {
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

/// The ticket's id as shown ("TICK00012", or "TEST" for "Send test").
fn shown_id(e: &Event) -> String {
    if e.test { "TEST".into() } else { format_id(e.ticket.id) }
}

/// The headline: "TICK00012 opened: Printer jams".
pub fn headline(e: &Event) -> String {
    let id = shown_id(e);
    let t = &e.ticket.title;
    let or_none = |v: &Option<String>, none: &str| v.clone().unwrap_or_else(|| none.to_string());
    match e.kind {
        "created" => format!("{id} opened: {t}"),
        "assigned" if e.field == Some("group") => format!("{id} moved to {}: {t}", or_none(&e.to, "no group")),
        "assigned" => match &e.to {
            Some(who) => format!("{id} assigned to {who}: {t}"),
            None => format!("{id} unassigned: {t}"),
        },
        "status" => format!(
            "{id} is now {} (was {}): {t}",
            status_label(e.to.as_deref().unwrap_or("")),
            status_label(e.from.as_deref().unwrap_or(""))
        ),
        "sla_warning" => format!("{id} is due soon: {t}"),
        "sla_breached" => format!("{id} is overdue: {t}"),
        _ => format!("{id}: {t}"),
    }
}

/// The details line: "P2 · Service Desk · Alex · by Sam".
pub fn details(e: &Event) -> String {
    let mut parts = Vec::new();
    if let Some(p) = e.ticket.priority {
        parts.push(format!("P{p}"));
    }
    parts.push(status_label(&e.ticket.status));
    parts.push(e.ticket.group.clone().unwrap_or_else(|| "no group".into()));
    parts.push(e.ticket.assignee.clone().unwrap_or_else(|| "unassigned".into()));
    if e.kind.starts_with("sla_") {
        if let Some(d) = &e.to {
            parts.push(d.clone());
        }
    } else if let Some(a) = &e.actor {
        parts.push(format!("by {a}"));
    }
    parts.join(" · ")
}

fn link(state: &AppState, e: &Event) -> Option<String> {
    if e.test {
        return None;
    }
    state.config.public_url.as_deref().map(|u| format!("{}/tickets/{}", u.trim_end_matches('/'), format_id(e.ticket.id)))
}

/// Slack's mrkdwn needs &, < and > escaped.
fn slack_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The request body for a format, and its content type.
pub fn body(format: Format, e: &Event, link: Option<&str>) -> (Vec<u8>, &'static str) {
    let (head, more) = (headline(e), details(e));
    match format {
        Format::Json => {
            let v = json!({
                "event": format!("ticket.{}", e.kind),
                "test": e.test,
                "ticket": {
                    "id": shown_id(e),
                    "title": e.ticket.title,
                    "status": e.ticket.status,
                    "priority": e.ticket.priority,
                    "group": e.ticket.group,
                    "assignee": e.ticket.assignee,
                    "url": link,
                },
                "change": { "field": e.field.or(match e.kind { "status" => Some("status"), _ => None }), "from": e.from, "to": e.to },
                "actor": e.actor,
                "text": head,
            });
            (v.to_string().into_bytes(), "application/json")
        }
        Format::Slack => {
            let head = slack_escape(&head);
            let id = shown_id(e);
            let head = match link {
                Some(l) => head.replacen(&id, &format!("<{l}|{id}>"), 1),
                None => head,
            };
            (json!({ "text": format!("{head}\n{}", slack_escape(&more)) }).to_string().into_bytes(), "application/json")
        }
        Format::Discord => {
            let id = shown_id(e);
            let head = match link {
                Some(l) => head.replacen(&id, &format!("[{id}](<{l}>)"), 1),
                None => head,
            };
            // Never let a ticket title ping @everyone or a role.
            (
                json!({ "content": format!("{head}\n{more}"), "allowed_mentions": { "parse": [] } }).to_string().into_bytes(),
                "application/json",
            )
        }
        Format::Ntfy => (more.into_bytes(), "text/plain; charset=utf-8"),
    }
}

/// ntfy's priority (1–5) for an event.
fn ntfy_priority(e: &Event) -> u8 {
    match (e.kind, e.ticket.priority) {
        ("sla_breached", _) | (_, Some(1)) => 5,
        ("sla_warning", _) | (_, Some(2)) => 4,
        (_, Some(4)) => 2,
        _ => 3,
    }
}

/// HMAC-SHA256 (RFC 2104), hex.
pub fn sign(secret: &[u8], body: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut key = [0u8; 64];
    if secret.len() > 64 {
        key[..32].copy_from_slice(&Sha256::digest(secret));
    } else {
        key[..secret.len()].copy_from_slice(secret);
    }
    let pad = |b: u8| key.iter().map(|k| k ^ b).collect::<Vec<u8>>();
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(body).finalize();
    let outer = Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize();
    outer.iter().map(|b| format!("{b:02x}")).collect()
}

/// Sends one event to one webhook, once. Ok: the HTTP status.
async fn send(state: &AppState, hook: &Hook, e: &Event) -> Result<String, String> {
    let url = state.secrets.decrypt(&hook.url_enc).map_err(|e| e.to_string())?;
    let link = link(state, e);
    let (payload, ctype) = body(hook.format, e, link.as_deref());
    let mut req = state.http.post(&url).header("Content-Type", ctype).header("X-OneTicket-Event", format!("ticket.{}", e.kind));
    if hook.format == Format::Json {
        if let Some(s) = &hook.secret_enc {
            let secret = state.secrets.decrypt(s).map_err(|e| e.to_string())?;
            req = req.header("X-OneTicket-Signature", format!("sha256={}", sign(secret.as_bytes(), &payload)));
        }
    }
    if hook.format == Format::Ntfy {
        let mut q = vec![("title", headline(e)), ("priority", ntfy_priority(e).to_string())];
        if let Some(l) = &link {
            q.push(("click", l.clone()));
        }
        req = req.query(&q);
    }
    let res = req.body(payload).send().await.map_err(|e| crate::smtp::error_chain(&e.into()))?;
    let status = res.status();
    if status.is_success() {
        Ok(status.to_string())
    } else {
        let text: String = res.text().await.unwrap_or_default().chars().take(200).collect();
        Err(format!("{status}{}{text}", if text.is_empty() { "" } else { ": " }))
    }
}

async fn record(db: &sqlx::SqlitePool, id: i64, r: &Result<String, String>) {
    let (status, error) = match r {
        Ok(s) => (Some(s.clone()), None),
        Err(e) => (None, Some(e.clone())),
    };
    let saved = sqlx::query(
        "UPDATE outgoing_webhooks SET last_sent_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), last_status = ?, last_error = ?
         WHERE id = ?",
    )
    .bind(status)
    .bind(error)
    .bind(id)
    .execute(db)
    .await;
    if let Err(e) = saved {
        tracing::error!("couldn't record an outgoing webhook's result: {e}");
    }
}

/// Whether a webhook wants this event for this ticket.
fn wants(hook: &Hook, e: &Event, group_id: Option<i64>) -> bool {
    hook.enabled
        && hook.events.split(',').any(|k| k == e.kind)
        && hook.group_id.is_none_or(|g| Some(g) == group_id)
        && hook.max_priority.is_none_or(|max| e.ticket.priority.is_some_and(|p| p <= max))
}

/// Sends an event to every webhook that wants it, in the background.
async fn dispatch(state: &AppState, e: Event, group_id: Option<i64>) -> AppResult<()> {
    let hooks: Vec<Hook> = sqlx::query_as(&format!("{SELECT} WHERE enabled")).fetch_all(&state.db).await?;
    for hook in hooks.into_iter().filter(|h| wants(h, &e, group_id)) {
        let (state, e) = (state.clone(), e.clone());
        tokio::spawn(async move {
            let mut r = send(&state, &hook, &e).await;
            for wait in RETRIES {
                if r.is_ok() {
                    break;
                }
                tokio::time::sleep(wait).await;
                r = send(&state, &hook, &e).await;
            }
            if let Err(err) = &r {
                tracing::warn!("outgoing webhook '{}' failed for {}: {err}", hook.name, format_id(e.ticket.id));
            }
            record(&state.db, hook.id, &r).await;
        });
    }
    Ok(())
}

/// For sla.rs: a ticket is due soon (`breached` false) or overdue.
pub fn sla(state: &AppState, ticket: i64, breached: bool, detail: String) {
    let state = state.clone();
    tokio::spawn(async move {
        let found = ticket_info(&state.db, ticket).await;
        if let Ok(Some((info, gid))) = found {
            let e = Event {
                kind: if breached { "sla_breached" } else { "sla_warning" },
                ticket: info,
                field: None,
                from: None,
                to: Some(detail),
                actor: None,
                test: false,
            };
            if let Err(err) = dispatch(&state, e, gid).await {
                tracing::warn!("outgoing webhooks: {err}");
            }
        }
    });
}

/// Turns ticket history after the cursor into events and sends them;
/// moves the cursor on. Returns how many events it found.
pub async fn dispatch_new(state: &AppState) -> AppResult<usize> {
    let cursor: i64 = sqlx::query_scalar("SELECT last_event_id FROM outgoing_webhook_cursor WHERE id = 1").fetch_one(&state.db).await?;
    type Row = (i64, i64, String, Option<String>, Option<String>, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT e.id, e.ticket_id, e.field, e.old_value, e.new_value,
                COALESCE(e.actor_label, NULLIF(u.display_name, ''), u.username)
         FROM ticket_events e LEFT JOIN users u ON u.id = e.actor_id
         WHERE e.id > ? ORDER BY e.id LIMIT 500",
    )
    .bind(cursor)
    .fetch_all(&state.db)
    .await?;
    let Some(last) = rows.last().map(|r| r.0) else { return Ok(0) };
    let any: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM outgoing_webhooks WHERE enabled)").fetch_one(&state.db).await?;
    let mut found = 0;
    if any {
        // A new ticket's group and assignee are part of "created".
        let created: Vec<i64> = rows.iter().filter(|r| r.2 == "created").map(|r| r.1).collect();
        for (_, ticket, field, old, new, actor) in &rows {
            let (kind, field) = match field.as_str() {
                "created" => ("created", None),
                "status" => ("status", None),
                "group" if !created.contains(ticket) => ("assigned", Some("group")),
                "assignee" if !created.contains(ticket) => ("assigned", Some("assignee")),
                _ => continue,
            };
            let Some((info, gid)) = ticket_info(&state.db, *ticket).await? else { continue };
            // "created" history holds the title, which isn't a change.
            let (from, to) = if kind == "created" { (None, None) } else { (old.clone(), new.clone()) };
            let e = Event { kind, ticket: info, field, from, to, actor: actor.clone(), test: false };
            dispatch(state, e, gid).await?;
            found += 1;
        }
    }
    sqlx::query("UPDATE outgoing_webhook_cursor SET last_event_id = ? WHERE id = 1").bind(last).execute(&state.db).await?;
    Ok(found)
}

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        loop {
            tick.tick().await;
            if let Err(e) = dispatch_new(&state).await {
                tracing::error!("outgoing webhooks: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: &'static str) -> Event {
        Event {
            kind,
            ticket: TicketInfo {
                id: 12,
                title: "Printer <jams> & @everyone".into(),
                status: "in_progress".into(),
                priority: Some(2),
                group: Some("Service Desk".into()),
                assignee: Some("Alex".into()),
            },
            field: None,
            from: Some("open".into()),
            to: Some("in_progress".into()),
            actor: Some("Sam".into()),
            test: false,
        }
    }

    #[test]
    fn signs_like_rfc_4231() {
        // RFC 4231 test case 2.
        assert_eq!(
            sign(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn describes_events() {
        assert_eq!(headline(&event("status")), "TICK00012 is now In progress (was Open): Printer <jams> & @everyone");
        assert_eq!(headline(&event("created")), "TICK00012 opened: Printer <jams> & @everyone");
        let mut a = event("assigned");
        a.field = Some("assignee");
        a.to = None;
        assert!(headline(&a).starts_with("TICK00012 unassigned"));
        assert_eq!(details(&event("status")), "P2 · In progress · Service Desk · Alex · by Sam");
    }

    #[test]
    fn formats_bodies_safely() {
        let e = event("created");
        let (slack, _) = body(Format::Slack, &e, Some("https://ot.example/tickets/TICK00012"));
        let slack = String::from_utf8(slack).unwrap();
        assert!(slack.contains("<https://ot.example/tickets/TICK00012|TICK00012>"));
        assert!(slack.contains("&lt;jams&gt; &amp;"));
        let (discord, _) = body(Format::Discord, &e, None);
        let v: serde_json::Value = serde_json::from_slice(&discord).unwrap();
        assert_eq!(v["allowed_mentions"]["parse"], json!([]));
        let (j, ct) = body(Format::Json, &e, None);
        let v: serde_json::Value = serde_json::from_slice(&j).unwrap();
        assert_eq!((v["event"].as_str(), v["ticket"]["id"].as_str(), ct), (Some("ticket.created"), Some("TICK00012"), "application/json"));
        assert_eq!(ntfy_priority(&e), 4);
    }

    #[test]
    fn checks_urls() {
        assert_eq!(check_url("https://hooks.slack.com/services/T/B/x").unwrap().1, "https://hooks.slack.com");
        assert_eq!(check_url(" http://ntfy:8080/alerts ").unwrap().1, "http://ntfy:8080");
        assert!(check_url("ftp://x").is_err());
        assert!(check_url("nonsense").is_err());
    }

    #[tokio::test]
    async fn the_cursor_skips_history_and_follows_new_events() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let t = sqlx::query("INSERT INTO tickets (title) VALUES ('t')").execute(&db).await.unwrap().last_insert_rowid();
        sqlx::query("UPDATE tickets SET status = 'resolved' WHERE id = ?").bind(t).execute(&db).await.unwrap();
        let state = crate::AppState {
            db: db.clone(),
            config: std::sync::Arc::new(crate::config::Config::for_tests()),
            http: reqwest::Client::new(),
            secrets: crate::crypto::SecretBox::from_key(&[7u8; 32]).unwrap(),
            monitors: crate::monitors::Checker::new().unwrap(),
            live: crate::live::Live::new(),
            presence: Default::default(),
            login_limiter: Default::default(),
            encrypted: false,
            portal: false,
        };
        // No webhook: the cursor still moves past the events, sending nothing.
        assert_eq!(dispatch_new(&state).await.unwrap(), 0);
        let max: i64 = sqlx::query_scalar("SELECT MAX(id) FROM ticket_events").fetch_one(&db).await.unwrap();
        let cursor: i64 = sqlx::query_scalar("SELECT last_event_id FROM outgoing_webhook_cursor").fetch_one(&db).await.unwrap();
        assert_eq!(cursor, max);
        // With one (pointing nowhere), a new status change is an event.
        sqlx::query(
            "INSERT INTO outgoing_webhooks (name, format, url_enc, url_hint, events) VALUES ('x', 'json', ?, 'http://127.0.0.1:9', 'status')",
        )
        .bind(state.secrets.encrypt("http://127.0.0.1:9/").unwrap())
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("UPDATE tickets SET status = 'open' WHERE id = ?").bind(t).execute(&db).await.unwrap();
        assert_eq!(dispatch_new(&state).await.unwrap(), 1);
        assert_eq!(dispatch_new(&state).await.unwrap(), 0);
    }

    #[test]
    fn filters_by_event_group_and_priority() {
        let hook = |events: &str, group: Option<i64>, max: Option<i64>| Hook {
            id: 1,
            name: "h".into(),
            enabled: true,
            format: Format::Json,
            url_enc: String::new(),
            url_hint: String::new(),
            secret_enc: None,
            events: events.into(),
            group_id: group,
            max_priority: max,
            last_sent_at: None,
            last_status: None,
            last_error: None,
        };
        let e = event("status");
        assert!(wants(&hook("created,status", None, None), &e, Some(3)));
        assert!(!wants(&hook("created", None, None), &e, Some(3)));
        assert!(!wants(&hook("status", Some(4), None), &e, Some(3)));
        assert!(wants(&hook("status", Some(3), Some(2)), &e, Some(3)));
        assert!(!wants(&hook("status", None, Some(1)), &e, Some(3)));
    }
}
