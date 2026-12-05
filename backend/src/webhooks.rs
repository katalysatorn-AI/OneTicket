//! Webhook health checks. Another system calls OneTicket when a service
//! goes down or comes back, and OneTicket opens and resolves tickets for it.
//! The caller can't know ticket numbers, so each service is tracked by what
//! the caller calls it: a "down" for a service opens a ticket (unless one is
//! already open), and an "up" resolves it.
//!
//! Each webhook has a secret URL, `/api/webhooks/<token>`, which accepts:
//!
//! - **Pangolin** alert webhooks: `{"event": "resource_unhealthy",
//!   "status": "unhealthy", "data": {"resourceName": "Plex", ...}}`, for
//!   sites, resources and health checks. Pangolin's test alerts are logged
//!   but never open tickets.
//! - **Uptime Kuma** webhooks: `{"heartbeat": {"status": 0}, "monitor":
//!   {"name": "Plex"}, "msg": "..."}`.
//! - **Anything else** as plain JSON, `{"service": "Plex", "status": "down",
//!   "message": "..."}`, or as query parameters on a GET or POST:
//!   `?service=Plex&status=down`.
//!
//! Each service can be linked to a CI, so its tickets come with that CI.
//! Pangolin names what it reports on ("resource" Plex), so a service is
//! linked automatically to the one CI with the same name, if there is
//! exactly one and it isn't retired. An admin can link it to another CI or
//! to none on the webhook's page; that always wins. Services Pangolin only
//! knows by number (a health check with no name) need linking by hand.

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, patch},
    Json, Router,
};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    tickets::{self, format_id, Outage},
    users::require_admin,
    AppState,
};

/// Calls kept per webhook in its recent-events log.
const EVENTS_KEPT: i64 = 50;
/// How much of a call's body is kept in the log.
const PAYLOAD_KEPT: usize = 4096;

// ---------------------------------------------------------------------------
// Reading a call

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Down,
    Up,
}

/// What a call says, whatever format it came in.
#[derive(Debug, PartialEq)]
pub struct Event {
    /// Lowercase key the service is tracked by, e.g. "resource:plex".
    pub key: String,
    /// The service's name for display, e.g. "Plex".
    pub name: String,
    /// The caller's word for the state: offline, unhealthy, down, ...
    pub status: String,
    /// Down, up, or neither (a status OneTicket doesn't act on, like
    /// Pangolin's "unknown").
    pub signal: Option<Signal>,
    /// Extra detail for the ticket and notes.
    pub detail: Option<String>,
    /// A test call (Pangolin's "Send test"): logged, never acted on.
    pub test: bool,
}

/// Down or up, from the many words monitoring tools use.
pub fn classify(status: &str) -> Option<Signal> {
    match status.trim().to_lowercase().as_str() {
        "down" | "offline" | "unhealthy" | "degraded" | "fail" | "failed" | "failure" | "failing" | "critical"
        | "error" | "problem" | "firing" | "alert" | "unreachable" | "0" | "false" => Some(Signal::Down),
        "up" | "online" | "healthy" | "ok" | "okay" | "resolved" | "recovered" | "recovery" | "success" | "1"
        | "true" => Some(Signal::Up),
        _ => None,
    }
}

fn text(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Pangolin's alert webhook. Its `event` says what kind of thing it is
/// about: a site, a resource or a health check.
fn pangolin(body: &Value) -> Option<Result<Event, String>> {
    let event = body.get("event")?.as_str()?;
    let data = body.get("data")?;
    let (kind, label) = [("health_check_", "health check"), ("resource_", "resource"), ("site_", "site")]
        .into_iter()
        .find(|(prefix, _)| event.starts_with(prefix))?;
    let field = |suffix: &str| {
        let camel = match kind {
            "health_check_" => "healthCheck",
            "resource_" => "resource",
            _ => "site",
        };
        text(data.get(format!("{camel}{suffix}")))
    };
    let test = data.get("test").and_then(Value::as_bool).unwrap_or(false);
    // Pangolin's "Send test" alerts don't follow the event's own shape: a
    // resource test names a site ("siteName": "Test Resource Alert"). Accept
    // any name for a test, since it's only logged.
    let any_name = || ["siteName", "resourceName", "healthCheckName"].into_iter().find_map(|k| text(data.get(k)));
    let Some(name) = field("Name")
        .or_else(|| field("Id").map(|id| format!("{label} {id}")))
        .or_else(|| test.then(|| any_name().unwrap_or_else(|| "Pangolin test".into())))
    else {
        return Some(Err(format!("Pangolin {event} event names no {label}")));
    };
    let status = text(body.get("status")).or_else(|| text(data.get("status"))).unwrap_or_else(|| "unknown".into());
    Some(Ok(Event {
        key: format!("{}:{}", kind.trim_end_matches('_'), name.to_lowercase()),
        signal: classify(&status),
        detail: Some(format!("Pangolin reported {label} {name} as {status} ({event}).")),
        test,
        name,
        status,
    }))
}

/// Uptime Kuma's webhook: a heartbeat (status 0 down, 1 up) for a monitor.
fn uptime_kuma(body: &Value) -> Option<Result<Event, String>> {
    let beat = body.get("heartbeat")?;
    // Kuma's "Test" button sends no heartbeat and no monitor.
    if beat.is_null() && body.get("monitor").is_some_and(Value::is_null) {
        return Some(Ok(Event {
            key: "kuma:test".into(),
            name: "Uptime Kuma test".into(),
            status: "test".into(),
            signal: None,
            detail: text(body.get("msg")),
            test: true,
        }));
    }
    let name = text(body.get("monitor")?.get("name"))?;
    let status = match beat.get("status").and_then(Value::as_i64) {
        Some(0) => "down",
        Some(1) => "up",
        Some(2) => "pending",
        Some(3) => "maintenance",
        _ => "unknown",
    };
    Some(Ok(Event {
        key: format!("kuma:{}", name.to_lowercase()),
        signal: classify(status),
        detail: text(beat.get("msg")).or_else(|| text(body.get("msg"))),
        name,
        status: status.into(),
        test: false,
    }))
}

/// Plain JSON or query parameters: a service name and a status.
fn generic(body: Option<&Value>, query: &HashMap<String, String>) -> Result<Event, String> {
    let pick = |keys: &[&str]| {
        keys.iter().find_map(|k| {
            query
                .get(*k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .or_else(|| text(body.and_then(|b| b.get(*k))))
        })
    };
    let name = pick(&["service", "name", "host", "monitor"])
        .ok_or("no service name: send \"service\" (in the JSON body or as ?service=)")?;
    let status = pick(&["status", "state"]).ok_or("no status: send \"status\", e.g. down or up")?;
    Ok(Event {
        key: format!("service:{}", name.to_lowercase()),
        signal: classify(&status),
        detail: pick(&["message", "msg", "description", "error"]),
        name,
        status,
        test: false,
    })
}

/// Reads a call. Query parameters win over the body, so a tool with a fixed
/// body can still be pointed at a service with ?service=.
pub fn read(body: &[u8], query: &HashMap<String, String>) -> Result<Event, String> {
    let json: Option<Value> = if body.iter().all(u8::is_ascii_whitespace) {
        None
    } else {
        Some(serde_json::from_slice(body).map_err(|e| format!("the body isn't JSON: {e}"))?)
    };
    if !query.contains_key("service") {
        if let Some(j) = &json {
            if let Some(e) = pangolin(j).or_else(|| uptime_kuma(j)) {
                return e;
            }
        }
    }
    generic(json.as_ref(), query)
}

// ---------------------------------------------------------------------------
// Acting on a call

#[derive(Serialize)]
pub struct Outcome {
    pub service: Option<String>,
    pub state: Option<&'static str>,
    pub outcome: String,
    pub ticket: Option<String>,
}

#[derive(sqlx::FromRow)]
struct ServiceRow {
    state: String,
    last_status: Option<String>,
    ticket_id: Option<i64>,
    ci_id: Option<i64>,
    ci_source: Option<String>,
    ci_task_ticket_id: Option<i64>,
}

async fn ticket_open(tx: &mut sqlx::SqliteConnection, id: Option<i64>) -> AppResult<Option<i64>> {
    let Some(id) = id else { return Ok(None) };
    Ok(sqlx::query_scalar("SELECT id FROM tickets WHERE id = ? AND status NOT IN ('resolved', 'closed')")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?)
}

async fn add_note(tx: &mut sqlx::SqliteConnection, ticket_id: i64, body: &str) -> AppResult<()> {
    sqlx::query("INSERT INTO ticket_notes (ticket_id, author_label, body) VALUES (?, 'Health check', ?)")
        .bind(ticket_id)
        .bind(body)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE tickets SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
        .bind(ticket_id)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// Updates the service's state and its ticket. Returns what happened.
async fn apply(
    tx: &mut sqlx::SqliteConnection,
    hook: &Hook,
    ev: &Event,
) -> AppResult<(Option<&'static str>, String, Option<i64>)> {
    let Some(signal) = ev.signal else {
        return Ok((None, format!("ignored: '{}' is neither down nor up", ev.status), None));
    };
    let existing: Option<ServiceRow> = sqlx::query_as(
        "SELECT state, last_status, ticket_id, ci_id, ci_source, ci_task_ticket_id FROM webhook_services
         WHERE webhook_id = ? AND service_key = ?",
    )
    .bind(hook.id)
    .bind(&ev.key)
    .fetch_optional(&mut *tx)
    .await?;
    let (was, last_status, ticket) = match &existing {
        Some(s) => (Some(s.state.as_str()), s.last_status.clone(), s.ticket_id),
        None => (None, None, None),
    };
    let detail = ev.detail.as_deref().map(|d| format!("\n\n{d}")).unwrap_or_default();

    // The CI: as linked before, or matched by name while it has none (and
    // an admin hasn't said "none").
    let (mut ci_id, mut ci_source) = match &existing {
        Some(s) => (s.ci_id, s.ci_source.clone()),
        None => (None, None),
    };
    if ci_id.is_none() && ci_source.as_deref() != Some("manual") {
        if let Some(found) = crate::cis::match_by_name(tx, &ev.name).await? {
            ci_id = Some(found);
            ci_source = Some("name".into());
        }
    }

    // A CI in maintenance: outages are logged on the CI (once per outage),
    // and no ticket is opened, reopened or noted.
    let maintenance = crate::cis::in_maintenance(tx, ci_id).await?;
    if maintenance {
        if let Some(ci) = ci_id {
            let changed = match signal {
                Signal::Down => was != Some("down"),
                Signal::Up => was == Some("down"),
            };
            if changed {
                let what = if signal == Signal::Down { ev.status.as_str() } else { "back up" };
                crate::cis::system_note(
                    tx,
                    ci,
                    &format!("Webhook \"{}\": {} is {what}.{}", hook.name, ev.name, if signal == Signal::Down {
                        " No ticket opened: this CI is in maintenance."
                    } else {
                        ""
                    }),
                )
                .await?;
            }
        }
    }

    // Down: keep a ticket that's still being worked on, reopen a resolved
    // one, and open a new one if it was closed (or there is none).
    let (state, outcome, ticket_id) = match signal {
        Signal::Down if maintenance => (
            "down",
            format!("down during maintenance of {}; logged on the CI, no ticket", crate::cis::format_id(ci_id.unwrap_or_default())),
            ticket,
        ),
        Signal::Down => match tickets::outage_ticket(tx, ticket).await? {
            // Still down. Say so on the ticket only if the status changed
            // (degraded -> unhealthy), so repeats don't flood it.
            Outage::Active(tid) if was == Some("down") => {
                if last_status.as_deref() != Some(ev.status.as_str()) {
                    add_note(tx, tid, &format!("{} is now {}.{detail}", ev.name, ev.status)).await?;
                    ("down", format!("still down, now {}; noted on {}", ev.status, format_id(tid)), Some(tid))
                } else {
                    ("down", format!("already down; {} is open", format_id(tid)), Some(tid))
                }
            }
            Outage::Active(tid) => {
                add_note(tx, tid, &format!("{} is {} again.{detail}", ev.name, ev.status)).await?;
                ("down", format!("down again; noted on {}, which is still open", format_id(tid)), Some(tid))
            }
            Outage::Reopened(tid) => {
                add_note(
                    tx,
                    tid,
                    &format!("{} is {} again. Reopened by the webhook \"{}\".{detail}", ev.name, ev.status, hook.name),
                )
                .await?;
                ("down", format!("down; reopened {}, which was resolved", format_id(tid)), Some(tid))
            }
            Outage::New => {
                let tid = open_ticket(tx, hook, ev).await?;
                let why = if ticket.is_some() { ", as the last one was closed" } else { "" };
                ("down", format!("down; opened {}{why}", format_id(tid)), Some(tid))
            }
        },
        // (Linking the CI to the ticket happens below, for every down.)
        Signal::Up => match ticket_open(tx, ticket).await? {
            Some(tid) => {
                if tickets::resolve(tx, tid).await? {
                    add_note(
                        tx,
                        tid,
                        &format!(
                            "{} is back {}. Resolved automatically by the webhook \"{}\".{detail}",
                            ev.name, ev.status, hook.name
                        ),
                    )
                    .await?;
                }
                // Keep the link: if it goes down again, the resolved ticket
                // is reopened rather than a new one opened.
                ("up", format!("back up; resolved {}", format_id(tid)), Some(tid))
            }
            None if was == Some("down") => ("up", "back up; its ticket was already resolved or closed".into(), ticket),
            None => ("up", "up; nothing to do".into(), ticket),
        },
    };

    let mut outcome = outcome;
    // The CI task: done once the service has a CI (e.g. one with its name
    // was created since); opened on an outage while it has none, unless an
    // admin said "no CI", and only once per service.
    let mut ci_task = existing.as_ref().and_then(|s| s.ci_task_ticket_id);
    if let Some(ci) = ci_id {
        finish_ci_task(tx, ci_task, Some(ci), None, &format!("{} now matches its Configuration Item by name.", ev.name)).await?;
    } else if signal == Signal::Down && ci_source.as_deref() != Some("manual") && ci_task.is_none() {
        let task = open_ci_task(tx, hook, ev, ticket_id).await?;
        outcome.push_str(&format!("; no Configuration Item, so opened {} to create one", format_id(task)));
        ci_task = Some(task);
    }
    if let (Signal::Down, Some(tid), Some(ci), false) = (signal, ticket_id, ci_id, maintenance) {
        let linked: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ticket_cis WHERE ticket_id = ? AND ci_id = ?)")
                .bind(tid)
                .bind(ci)
                .fetch_one(&mut *tx)
                .await?;
        if !linked {
            if crate::cis::link_to_ticket(tx, tid, ci).await? {
                outcome.push_str(&format!("; linked {}", crate::cis::format_id(ci)));
            } else {
                outcome.push_str(&format!("; {} is retired, so not linked", crate::cis::format_id(ci)));
            }
        }
    }

    sqlx::query(
        "INSERT INTO webhook_services
            (webhook_id, service_key, name, state, last_status, last_message, ticket_id, ci_id, ci_source,
             ci_task_ticket_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (webhook_id, service_key) DO UPDATE SET
            name = excluded.name, last_status = excluded.last_status, last_message = excluded.last_message,
            ticket_id = excluded.ticket_id, ci_id = excluded.ci_id, ci_source = excluded.ci_source,
            ci_task_ticket_id = excluded.ci_task_ticket_id, last_event_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
            state_changed_at = CASE WHEN state = excluded.state THEN state_changed_at
                                    ELSE strftime('%Y-%m-%dT%H:%M:%SZ', 'now') END,
            state = excluded.state",
    )
    .bind(hook.id)
    .bind(&ev.key)
    .bind(&ev.name)
    .bind(state)
    .bind(&ev.status)
    .bind(&ev.detail)
    .bind(ticket_id)
    .bind(ci_id)
    .bind(&ci_source)
    .bind(ci_task)
    .execute(&mut *tx)
    .await?;
    Ok((Some(state), outcome, ticket_id))
}

/// Opens the task "Create a CI for <service>", in the system user's name.
async fn open_ci_task(tx: &mut sqlx::SqliteConnection, hook: &Hook, ev: &Event, outage: Option<i64>) -> AppResult<i64> {
    let title = format!("Create a Configuration Item for {}", ev.name);
    let outage = outage.map(|t| format!(" ({})", format_id(t))).unwrap_or_default();
    let description = format!(
        "The webhook \"{hook}\" reported **{name}** as {status}{outage}, but no Configuration Item matches it, so its outage \
         tickets can't say what is affected.\n\n\
         Use **Configuration Item for this service** on this ticket to create a Configuration Item for {name}, or to link an existing one. \
         That links the service to the Configuration Item, adds the Configuration Item to its open outage ticket and resolves this task. \
         If {name} shouldn't have a Configuration Item, an admin can choose *No Configuration Item* there instead.",
        hook = hook.name,
        name = ev.name,
        status = ev.status,
    );
    let id = sqlx::query(&format!(
        "INSERT INTO tickets (title, description, created_by, assignment_group_id) VALUES (?, ?, ({}), {})",
        crate::users::SYSTEM_USER_SQL,
        crate::tickets::DEFAULT_GROUP_SQL
    ))
    .bind(title)
    .bind(description)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    crate::groups::auto_assign(&mut *tx, id).await?;
    Ok(id)
}

/// Resolves a service's open CI task, adding the CI to it (if any) and a
/// note: `by` writes it, or the system ("Health check") if None.
async fn finish_ci_task(
    tx: &mut sqlx::SqliteConnection,
    task: Option<i64>,
    ci: Option<i64>,
    by: Option<i64>,
    note: &str,
) -> AppResult<()> {
    let Some(task) = ticket_open(tx, task).await? else { return Ok(()) };
    if let Some(ci) = ci {
        crate::cis::link_to_ticket(tx, task, ci).await?;
    }
    tickets::resolve(tx, task).await?;
    let body = format!("{note} Resolved automatically, as the service's Configuration Item is settled.");
    match by {
        Some(user) => {
            sqlx::query("INSERT INTO ticket_notes (ticket_id, author_id, body) VALUES (?, ?, ?)")
                .bind(task)
                .bind(user)
                .bind(&body)
                .execute(&mut *tx)
                .await?;
        }
        None => add_note(tx, task, &body).await?,
    }
    Ok(())
}

/// What a CI task ticket is about (GET /api/tickets/{id}/ci-task).
#[derive(Serialize, sqlx::FromRow)]
pub struct CiTask {
    pub webhook_id: i64,
    pub webhook: String,
    pub service_id: i64,
    pub service: String,
    pub state: String,
    #[sqlx(skip)]
    pub ci: Option<String>,
    #[serde(skip)]
    pub ci_id: Option<i64>,
    pub ci_name: Option<String>,
    pub ci_source: Option<String>,
    #[sqlx(skip)]
    pub outage_ticket: Option<String>,
    #[serde(skip)]
    pub ticket_id: Option<i64>,
}

async fn ci_task_for(db: &sqlx::SqlitePool, ticket: i64) -> AppResult<Option<CiTask>> {
    let task: Option<CiTask> = sqlx::query_as(
        "SELECT s.webhook_id, w.name AS webhook, s.id AS service_id, s.name AS service, s.state,
                s.ci_id, c.name AS ci_name, s.ci_source, s.ticket_id
         FROM webhook_services s JOIN webhooks w ON w.id = s.webhook_id LEFT JOIN cis c ON c.id = s.ci_id
         WHERE s.ci_task_ticket_id = ?",
    )
    .bind(ticket)
    .fetch_optional(db)
    .await?;
    Ok(task.map(|t| CiTask { ci: t.ci_id.map(crate::cis::format_id), outage_ticket: t.ticket_id.map(format_id), ..t }))
}

fn ticket_path_id(id: &str) -> AppResult<i64> {
    crate::tickets::parse_id(id).ok_or(AppError::NotFound)
}

/// GET /api/tickets/{id}/ci-task: the service this ticket is the CI task
/// for, or null.
pub async fn get_ci_task(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Option<CiTask>>> {
    Ok(Json(ci_task_for(&state.db, ticket_path_id(&id)?).await?))
}

#[derive(Deserialize)]
pub struct CiTaskChoice {
    /// The CI to link the service to ("CI00003"), e.g. one just created;
    /// null: the service gets no CI (admins only).
    pub ci_id: Option<String>,
}

/// POST /api/tickets/{id}/ci-task: settle the service's CI from its task
/// ticket. Links the service to the CI (as an admin's choice, so it sticks),
/// adds the CI to the service's open outage ticket and resolves the task.
/// Anyone can link a CI (creating one has its own rules); only admins can
/// say the service gets none.
pub async fn do_ci_task(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<CiTaskChoice>,
) -> AppResult<Json<Option<CiTask>>> {
    let tid = ticket_path_id(&id)?;
    let task = ci_task_for(&state.db, tid).await?.ok_or(AppError::NotFound)?;
    let ci = match req.ci_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => {
            require_admin(&me)?;
            None
        }
        Some(raw) => {
            let ci = crate::cis::parse_id(raw).ok_or_else(|| AppError::BadRequest(format!("{raw} isn't a Configuration Item ID")))?;
            let status: Option<String> =
                sqlx::query_scalar("SELECT status FROM cis WHERE id = ?").bind(ci).fetch_optional(&state.db).await?;
            match status.as_deref() {
                None => return Err(AppError::BadRequest(format!("{raw} does not exist"))),
                Some("retired") => return Err(AppError::BadRequest(format!("{raw} is retired"))),
                _ => Some(ci),
            }
        }
    };
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    sqlx::query("UPDATE webhook_services SET ci_id = ?, ci_source = 'manual' WHERE id = ?")
        .bind(ci)
        .bind(task.service_id)
        .execute(&mut *tx)
        .await?;
    if let (Some(ci), Some(outage)) = (ci, ticket_open(&mut tx, task.ticket_id).await?) {
        crate::cis::link_to_ticket(&mut tx, outage, ci).await?;
    }
    let note = match ci {
        Some(ci) => format!("Linked the service {} to {}.", task.service, crate::cis::format_id(ci)),
        None => format!("Set the service {} to have no Configuration Item.", task.service),
    };
    // (A task that's already resolved or closed is left as it is.)
    finish_ci_task(&mut tx, Some(tid), ci, Some(me.id), &note).await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(ci_task_for(&state.db, tid).await?))
}

async fn open_ticket(tx: &mut sqlx::SqliteConnection, hook: &Hook, ev: &Event) -> AppResult<i64> {
    let title = format!("{} is {}", ev.name, ev.status);
    let description = format!(
        "The webhook \"{hook}\" reported {name} as {status}.{detail}\n\n\
         This ticket is resolved automatically when the webhook reports {name} as up again.",
        hook = hook.name,
        name = ev.name,
        status = ev.status,
        detail = ev.detail.as_deref().map(|d| format!("\n\n{d}")).unwrap_or_default(),
    );
    // Opened by the hidden system user, not the admin who added the webhook.
    let id = sqlx::query(&format!(
        // An outage: the service is down for everyone who uses it.
        "INSERT INTO tickets (title, description, created_by, assignment_group_id, impact, degradation, priority)
         VALUES (?, ?, ({}), {}, 'everyone', 'down',
                 (SELECT priority FROM priority_matrix WHERE impact = 'everyone' AND degradation = 'down'))",
        crate::users::SYSTEM_USER_SQL,
        crate::tickets::DEFAULT_GROUP_SQL
    ))
    .bind(title)
    .bind(description)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    crate::groups::auto_assign(&mut *tx, id).await?;
    Ok(id)
}

#[derive(sqlx::FromRow)]
struct Hook {
    id: i64,
    name: String,
    enabled: bool,
}

fn clip(body: &[u8]) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    let s = String::from_utf8_lossy(body);
    let mut end = s.len().min(PAYLOAD_KEPT);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    Some(s[..end].to_string())
}

/// GET or POST /api/webhooks/{token}: no session; the token is the secret.
async fn receive(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    body: Bytes,
) -> AppResult<impl IntoResponse> {
    let hook: Hook = sqlx::query_as("SELECT id, name, enabled FROM webhooks WHERE token = ?")
        .bind(&token)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;

    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::System(&format!("Webhook \"{}\"", hook.name))).await?;
    let parsed = read(&body, &query);
    let (status, result) = match &parsed {
        Err(why) => (
            StatusCode::BAD_REQUEST,
            Outcome { service: None, state: None, outcome: format!("rejected: {why}"), ticket: None },
        ),
        Ok(ev) if !hook.enabled => (
            StatusCode::OK,
            Outcome {
                service: Some(ev.name.clone()),
                state: None,
                outcome: "ignored: this webhook is turned off".into(),
                ticket: None,
            },
        ),
        Ok(ev) if ev.test => (
            StatusCode::OK,
            Outcome {
                service: Some(ev.name.clone()),
                state: None,
                outcome: "test received; no ticket opened".into(),
                ticket: None,
            },
        ),
        Ok(ev) => {
            let (st, outcome, tid) = apply(&mut tx, &hook, ev).await?;
            (StatusCode::OK, Outcome { service: Some(ev.name.clone()), state: st, outcome, ticket: tid.map(format_id) })
        }
    };

    let (service, ev_status) = match &parsed {
        Ok(ev) => (Some(ev.name.as_str()), Some(ev.status.as_str())),
        Err(_) => (None, None),
    };
    sqlx::query("INSERT INTO webhook_events (webhook_id, service, status, outcome, ticket_id, payload) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(hook.id)
        .bind(service)
        .bind(ev_status)
        .bind(&result.outcome)
        .bind(result.ticket.as_deref().and_then(tickets::parse_id))
        .bind(clip(&body))
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM webhook_events WHERE webhook_id = ? AND id NOT IN
           (SELECT id FROM webhook_events WHERE webhook_id = ? ORDER BY id DESC LIMIT ?)",
    )
    .bind(hook.id)
    .bind(hook.id)
    .bind(EVENTS_KEPT)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE webhooks SET last_received_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
        .bind(hook.id)
        .execute(&mut *tx)
        .await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    // POSTs are announced by the API middleware; GET calls change tickets too.
    if result.state.is_some() {
        state.live.tickets_changed();
    }

    tracing::info!(webhook = %hook.name, "webhook call: {}", result.outcome);
    Ok((status, Json(result)))
}

/// Mounted at /api/webhooks: the URL callers use.
pub fn receiver() -> Router<AppState> {
    Router::new().route("/{token}", get(receive).post(receive))
}

// ---------------------------------------------------------------------------
// Admin API

fn new_token() -> String {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Serialize, sqlx::FromRow)]
pub struct ServiceView {
    pub id: i64,
    pub name: String,
    pub state: String,
    pub last_status: Option<String>,
    pub last_message: Option<String>,
    pub last_event_at: String,
    pub state_changed_at: String,
    #[serde(skip)]
    pub ticket_id: Option<i64>,
    #[sqlx(skip)]
    pub ticket: Option<String>,
    #[serde(skip)]
    pub ci_id: Option<i64>,
    /// The linked CI, e.g. "CI00003", and its name.
    #[sqlx(skip)]
    pub ci: Option<String>,
    pub ci_name: Option<String>,
    /// The CI is in maintenance: outages are logged on it, no tickets.
    pub ci_maintenance: bool,
    /// How the CI was linked: "name" (automatically), "manual" (by an
    /// admin; with no CI it means "never link"), or None (not yet).
    pub ci_source: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct EventView {
    pub id: i64,
    pub received_at: String,
    pub service: Option<String>,
    pub status: Option<String>,
    pub outcome: String,
    #[serde(skip)]
    pub ticket_id: Option<i64>,
    #[sqlx(skip)]
    pub ticket: Option<String>,
    pub payload: Option<String>,
}

#[derive(Serialize)]
pub struct WebhookView {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    /// The URL to give the caller. Absolute when PUBLIC_URL is set.
    pub url: String,
    pub last_received_at: Option<String>,
    pub created_at: String,
    pub services: Vec<ServiceView>,
    pub events: Vec<EventView>,
}

async fn view(state: &AppState, id: i64) -> AppResult<WebhookView> {
    let (name, enabled, token, last_received_at, created_at): (String, bool, String, Option<String>, String) =
        sqlx::query_as("SELECT name, enabled, token, last_received_at, created_at FROM webhooks WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(AppError::NotFound)?;
    let mut services: Vec<ServiceView> = sqlx::query_as(
        "SELECT s.id, s.name, s.state, s.last_status, s.last_message, s.last_event_at, s.state_changed_at,
                s.ticket_id, s.ci_id, c.name AS ci_name, COALESCE(c.status = 'maintenance', 0) AS ci_maintenance, s.ci_source
         FROM webhook_services s LEFT JOIN cis c ON c.id = s.ci_id
         WHERE s.webhook_id = ? ORDER BY s.state = 'up', s.name COLLATE NOCASE",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    for s in &mut services {
        s.ticket = s.ticket_id.map(format_id);
        s.ci = s.ci_id.map(crate::cis::format_id);
    }
    let mut events: Vec<EventView> = sqlx::query_as(
        "SELECT id, received_at, service, status, outcome, ticket_id, payload
         FROM webhook_events WHERE webhook_id = ? ORDER BY id DESC LIMIT 20",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    for e in &mut events {
        e.ticket = e.ticket_id.map(format_id);
    }
    let base = state.config.public_url.as_deref().unwrap_or("").trim_end_matches('/');
    Ok(WebhookView {
        id,
        name,
        enabled,
        url: format!("{base}/api/webhooks/{token}"),
        last_received_at,
        created_at,
        services,
        events,
    })
}

async fn list(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<WebhookView>>> {
    require_admin(&me)?;
    let ids: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM webhooks ORDER BY name COLLATE NOCASE").fetch_all(&state.db).await?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(view(&state, id).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct NewWebhook {
    pub name: String,
}

fn clean_name(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("give the webhook a name, e.g. Pangolin".into()));
    }
    Ok(name.chars().take(100).collect())
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<NewWebhook>,
) -> AppResult<Json<WebhookView>> {
    require_admin(&me)?;
    let id = sqlx::query("INSERT INTO webhooks (name, token, created_by) VALUES (?, ?, ?)")
        .bind(clean_name(&req.name)?)
        .bind(new_token())
        .bind(me.id)
        .execute(&state.db)
        .await?
        .last_insert_rowid();
    Ok(Json(view(&state, id).await?))
}

#[derive(Deserialize)]
pub struct UpdateWebhook {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    /// Replace the secret in the URL; the old URL stops working.
    #[serde(default)]
    pub new_token: bool,
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateWebhook>,
) -> AppResult<Json<WebhookView>> {
    require_admin(&me)?;
    view(&state, id).await?; // 404 if it doesn't exist
    let name = req.name.as_deref().map(clean_name).transpose()?;
    sqlx::query(
        "UPDATE webhooks SET name = COALESCE(?, name), enabled = COALESCE(?, enabled),
            token = CASE WHEN ? THEN ? ELSE token END,
            updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
    )
    .bind(name)
    .bind(req.enabled)
    .bind(req.new_token)
    .bind(new_token())
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(Json(view(&state, id).await?))
}

async fn remove(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    require_admin(&me)?;
    let n = sqlx::query("DELETE FROM webhooks WHERE id = ?").bind(id).execute(&state.db).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Forget a service (e.g. one that was renamed). Its ticket stays as it is.
async fn forget_service(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, service_id)): Path<(i64, i64)>,
) -> AppResult<StatusCode> {
    require_admin(&me)?;
    let n = sqlx::query("DELETE FROM webhook_services WHERE id = ? AND webhook_id = ?")
        .bind(service_id)
        .bind(id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ServiceCi {
    /// A CI ID ("CI00003") to link, or null for "never link".
    #[serde(default, deserialize_with = "crate::tickets::double_option")]
    pub ci_id: Option<Option<String>>,
    /// True: forget the admin's choice and match by name again.
    #[serde(default)]
    pub match_by_name: bool,
}

/// PATCH /api/webhook-checks/{id}/services/{service_id}: link a service to
/// a CI (or to none, or back to matching by name). A newly linked CI is
/// added to the service's open ticket too.
async fn set_service_ci(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, service_id)): Path<(i64, i64)>,
    Json(req): Json<ServiceCi>,
) -> AppResult<Json<WebhookView>> {
    require_admin(&me)?;
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    let (name, ticket, task): (String, Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT name, ticket_id, ci_task_ticket_id FROM webhook_services WHERE id = ? AND webhook_id = ?",
    )
    .bind(service_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    let (ci, source) = if req.match_by_name {
        let found = crate::cis::match_by_name(&mut tx, &name).await?;
        (found, found.map(|_| "name"))
    } else {
        let Some(choice) = req.ci_id else {
            return Err(AppError::BadRequest("give ci_id (a Configuration Item ID or null) or match_by_name".into()));
        };
        let ci = match choice.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(raw) => {
                let ci =
                    crate::cis::parse_id(raw).ok_or_else(|| AppError::BadRequest(format!("{raw} isn't a Configuration Item ID")))?;
                let status: Option<String> =
                    sqlx::query_scalar("SELECT status FROM cis WHERE id = ?").bind(ci).fetch_optional(&mut *tx).await?;
                match status.as_deref() {
                    None => return Err(AppError::BadRequest(format!("{raw} does not exist"))),
                    Some("retired") => return Err(AppError::BadRequest(format!("{raw} is retired"))),
                    _ => Some(ci),
                }
            }
        };
        (ci, Some("manual"))
    };
    sqlx::query("UPDATE webhook_services SET ci_id = ?, ci_source = ? WHERE id = ?")
        .bind(ci)
        .bind(source)
        .bind(service_id)
        .execute(&mut *tx)
        .await?;
    if let (Some(ci), Some(tid)) = (ci, ticket_open(&mut tx, ticket).await?) {
        crate::cis::link_to_ticket(&mut tx, tid, ci).await?;
    }
    // A CI (or "no CI") chosen in Settings settles its CI task too.
    if ci.is_some() || source == Some("manual") {
        let note = match ci {
            Some(ci) => format!("Linked the service {name} to {} in Settings.", crate::cis::format_id(ci)),
            None => format!("Set the service {name} to have no Configuration Item in Settings."),
        };
        finish_ci_task(&mut tx, task, ci, Some(me.id), &note).await?;
    }
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(view(&state, id).await?))
}

/// Mounted at /api/webhook-checks (admin).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", patch(update).delete(remove))
        .route("/{id}/services/{service_id}", delete(forget_service).patch(set_service_ci))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn reads_pangolin_resource_alerts() {
        let body = br#"{"event":"resource_unhealthy","timestamp":"2026-12-05T00:00:00Z","status":"unhealthy",
                        "data":{"orgId":"home","resourceName":"Plex"}}"#;
        let ev = read(body, &q(&[])).unwrap();
        assert_eq!(ev.key, "resource:plex");
        assert_eq!(ev.name, "Plex");
        assert_eq!(ev.status, "unhealthy");
        assert_eq!(ev.signal, Some(Signal::Down));
        assert!(!ev.test);

        // The toggle event for the same resource matches the same service.
        let up = br#"{"event":"resource_toggle","status":"healthy","data":{"resourceId":12,"status":"healthy","resourceName":"Plex"}}"#;
        let ev2 = read(up, &q(&[])).unwrap();
        assert_eq!(ev2.key, ev.key);
        assert_eq!(ev2.signal, Some(Signal::Up));
    }

    #[test]
    fn reads_pangolin_sites_health_checks_and_tests() {
        let site = br#"{"event":"site_offline","status":"offline","data":{"siteName":"Home lab","test":true}}"#;
        let ev = read(site, &q(&[])).unwrap();
        assert_eq!((ev.key.as_str(), ev.signal, ev.test), ("site:home lab", Some(Signal::Down), true));

        // Pangolin's resource test alert names a site, not a resource.
        let t = br#"{"event":"resource_toggle","status":"unhealthy","data":{"orgId":"o","status":"unhealthy","siteName":"Test Resource Alert","test":true}}"#;
        let ev = read(t, &q(&[])).unwrap();
        assert_eq!((ev.name.as_str(), ev.test), ("Test Resource Alert", true));

        let hc = br#"{"event":"health_check_toggle","status":"unknown","data":{"healthCheckId":4,"status":"unknown"}}"#;
        let ev = read(hc, &q(&[])).unwrap();
        assert_eq!(
            (ev.key.as_str(), ev.name.as_str(), ev.signal),
            ("health_check:health check 4", "health check 4", None)
        );
    }

    #[test]
    fn reads_uptime_kuma() {
        let body =
            br#"{"heartbeat":{"status":0,"msg":"timeout"},"monitor":{"name":"NAS"},"msg":"[NAS] [Down] timeout"}"#;
        let ev = read(body, &q(&[])).unwrap();
        assert_eq!(
            (ev.key.as_str(), ev.signal, ev.detail.as_deref()),
            ("kuma:nas", Some(Signal::Down), Some("timeout"))
        );
        let test = read(br#"{"heartbeat":null,"monitor":null,"msg":"Uptime Kuma test"}"#, &q(&[])).unwrap();
        assert!(test.test);
    }

    #[test]
    fn reads_generic_json_and_query() {
        let ev = read(br#"{"service":"VPN","status":"DOWN","message":"no route"}"#, &q(&[])).unwrap();
        assert_eq!(
            (ev.key.as_str(), ev.signal, ev.detail.as_deref()),
            ("service:vpn", Some(Signal::Down), Some("no route"))
        );

        let ev = read(b"", &q(&[("service", "VPN"), ("status", "ok")])).unwrap();
        assert_eq!((ev.key.as_str(), ev.signal), ("service:vpn", Some(Signal::Up)));

        // ?service= wins over a body in another format.
        let ev = read(
            br#"{"event":"site_offline","status":"offline","data":{"siteName":"x"}}"#,
            &q(&[("service", "Edge"), ("status", "down")]),
        )
        .unwrap();
        assert_eq!(ev.key, "service:edge");
    }

    #[test]
    fn rejects_what_it_cant_read() {
        assert!(read(b"not json", &q(&[])).unwrap_err().contains("JSON"));
        assert!(read(br#"{"status":"down"}"#, &q(&[])).unwrap_err().contains("service"));
        assert!(read(br#"{"service":"x"}"#, &q(&[])).unwrap_err().contains("status"));
        assert!(read(br#"{"event":"resource_unhealthy","status":"unhealthy","data":{}}"#, &q(&[]))
            .unwrap_err()
            .contains("names no resource"));
    }

    #[test]
    fn classifies_statuses() {
        for s in ["down", "Offline", "unhealthy", "degraded", "critical", "firing", "0"] {
            assert_eq!(classify(s), Some(Signal::Down), "{s}");
        }
        for s in ["up", "online", "Healthy", "ok", "resolved", "1"] {
            assert_eq!(classify(s), Some(Signal::Up), "{s}");
        }
        assert_eq!(classify("unknown"), None);
        assert_eq!(classify("pending"), None);
    }

    #[tokio::test]
    async fn pangolin_services_link_to_the_ci_with_their_name() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        sqlx::query("INSERT INTO users (username) VALUES ('admin')").execute(&db).await.unwrap();
        sqlx::query("INSERT INTO webhooks (name, token, created_by) VALUES ('Pangolin', 't', 1)")
            .execute(&db)
            .await
            .unwrap();
        // CI00001 Plex; two CIs called Jellyfin (ambiguous).
        for name in ["Plex", "Jellyfin", "jellyfin"] {
            sqlx::query("INSERT INTO cis (name) VALUES (?)").bind(name).execute(&db).await.unwrap();
        }
        let hook = Hook { id: 1, name: "Pangolin".into(), enabled: true };
        let down = |name: &str| {
            let body =
                format!(r#"{{"event":"resource_unhealthy","status":"unhealthy","data":{{"resourceName":"{name}"}}}}"#);
            read(body.as_bytes(), &HashMap::new()).unwrap()
        };
        let mut tx = db.begin().await.unwrap();
        let (_, outcome, tid) = apply(&mut tx, &hook, &down("plex")).await.unwrap();
        assert!(outcome.ends_with("; linked CI00001"), "{outcome}");
        // Opened by the system user, not the admin who added the webhook.
        let by_system: bool =
            sqlx::query_scalar("SELECT u.is_system FROM tickets t JOIN users u ON u.id = t.created_by WHERE t.id = ?")
                .bind(tid)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert!(by_system);
        let cis: Vec<i64> = sqlx::query_scalar("SELECT ci_id FROM ticket_cis WHERE ticket_id = ?")
            .bind(tid)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        assert_eq!(cis, vec![1]);
        let (ci, source): (Option<i64>, Option<String>) =
            sqlx::query_as("SELECT ci_id, ci_source FROM webhook_services WHERE service_key = 'resource:plex'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!((ci, source.as_deref()), (Some(1), Some("name")));

        // Plex has a CI, so no CI task was opened for it.
        assert!(!outcome.contains("to create one"), "{outcome}");

        // Two CIs share the name: no guess, so a CI task is opened, once.
        let (_, outcome, _) = apply(&mut tx, &hook, &down("Jellyfin")).await.unwrap();
        assert!(!outcome.contains("linked"), "{outcome}");
        assert!(outcome.contains("to create one"), "{outcome}");
        let task: i64 = sqlx::query_scalar("SELECT ci_task_ticket_id FROM webhook_services WHERE name = 'Jellyfin'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let title: String =
            sqlx::query_scalar("SELECT title FROM tickets WHERE id = ?").bind(task).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(title, "Create a Configuration Item for Jellyfin");
        let up = read(
            br#"{"event":"resource_healthy","status":"healthy","data":{"resourceName":"Jellyfin"}}"#,
            &HashMap::new(),
        )
        .unwrap();
        apply(&mut tx, &hook, &up).await.unwrap();
        let (_, outcome, _) = apply(&mut tx, &hook, &down("Jellyfin")).await.unwrap();
        assert!(!outcome.contains("to create one"), "{outcome}");

        // Once a CI with the name is the only one, it matches and the task
        // is resolved with the CI on it.
        sqlx::query("UPDATE cis SET name = 'Jellyfin (old)' WHERE id = 3").execute(&mut *tx).await.unwrap();
        let (_, outcome, _) = apply(&mut tx, &hook, &down("Jellyfin")).await.unwrap();
        assert!(outcome.contains("linked CI00002"), "{outcome}");
        let (status, cis): (String, i64) = sqlx::query_as(
            "SELECT status, (SELECT COUNT(*) FROM ticket_cis WHERE ticket_id = t.id AND ci_id = 2) FROM tickets t WHERE id = ?",
        )
        .bind(task)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!((status.as_str(), cis), ("resolved", 1));

        // An admin's "never link" sticks, even though the name matches.
        sqlx::query(
            "UPDATE webhook_services SET ci_id = NULL, ci_source = 'manual' WHERE service_key = 'resource:plex'",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("UPDATE tickets SET status = 'closed'").execute(&mut *tx).await.unwrap();
        let (_, outcome, _) = apply(&mut tx, &hook, &down("Plex")).await.unwrap();
        assert!(outcome.starts_with("down; opened") && !outcome.contains("linked"), "{outcome}");
    }

    #[tokio::test]
    async fn outages_of_a_ci_in_maintenance_open_no_ticket() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        sqlx::query("INSERT INTO users (username) VALUES ('admin')").execute(&db).await.unwrap();
        sqlx::query("INSERT INTO webhooks (name, token, created_by) VALUES ('Pangolin', 't', 1)").execute(&db).await.unwrap();
        sqlx::query("INSERT INTO cis (name, status) VALUES ('Plex', 'maintenance')").execute(&db).await.unwrap();
        let hook = Hook { id: 1, name: "Pangolin".into(), enabled: true };
        let event = |kind: &str, status: &str| {
            let body = format!(r#"{{"event":"resource_{kind}","status":"{status}","data":{{"resourceName":"Plex"}}}}"#);
            read(body.as_bytes(), &HashMap::new()).unwrap()
        };
        let mut tx = db.begin().await.unwrap();
        let count = |sql: &'static str| sqlx::query_scalar::<_, i64>(sql);

        // Down during maintenance: logged on the CI, once; no ticket.
        let (_, outcome, tid) = apply(&mut tx, &hook, &event("unhealthy", "unhealthy")).await.unwrap();
        assert!(outcome.contains("maintenance of CI00001"), "{outcome}");
        assert_eq!(tid, None);
        apply(&mut tx, &hook, &event("unhealthy", "unhealthy")).await.unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM tickets").fetch_one(&mut *tx).await.unwrap(), 0);
        assert_eq!(count("SELECT COUNT(*) FROM ci_notes WHERE ci_id = 1").fetch_one(&mut *tx).await.unwrap(), 1);
        apply(&mut tx, &hook, &event("healthy", "healthy")).await.unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM ci_notes WHERE ci_id = 1").fetch_one(&mut *tx).await.unwrap(), 2);

        // Out of maintenance: a ticket opens as usual, and isn't reopened
        // once the CI is back in maintenance.
        sqlx::query("UPDATE cis SET status = 'active'").execute(&mut *tx).await.unwrap();
        let (_, _, tid) = apply(&mut tx, &hook, &event("unhealthy", "unhealthy")).await.unwrap();
        let tid = tid.expect("a ticket");
        apply(&mut tx, &hook, &event("healthy", "healthy")).await.unwrap();
        sqlx::query("UPDATE cis SET status = 'maintenance'").execute(&mut *tx).await.unwrap();
        apply(&mut tx, &hook, &event("unhealthy", "unhealthy")).await.unwrap();
        let status: String =
            sqlx::query_scalar("SELECT status FROM tickets WHERE id = ?").bind(tid).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(status, "resolved");
    }
}
