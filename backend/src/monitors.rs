//! Health checks. Admins add URLs in Settings; a background task requests
//! each one on its own interval. After `failure_threshold` failed checks in a
//! row the monitor is down and a ticket is opened for it. The first good check
//! after that resolves the ticket (with a note saying so) and the monitor is
//! up again. A monitor never has more than one open ticket.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    extract::{Path, State},
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    tickets::{self, format_id},
    users::require_admin,
    AppState,
};

/// How often the checker looks for monitors that are due.
const TICK: Duration = Duration::from_secs(5);

const MIN_INTERVAL: i64 = 10;
const MAX_INTERVAL: i64 = 86_400;
const MAX_TIMEOUT: i64 = 60;
const MAX_THRESHOLD: i64 = 100;

#[derive(Serialize, sqlx::FromRow)]
pub struct Monitor {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub interval_secs: i64,
    pub timeout_secs: i64,
    /// None means any 2xx.
    pub expected_status: Option<i64>,
    pub failure_threshold: i64,
    /// pending, up or down.
    pub state: String,
    pub consecutive_failures: i64,
    pub last_checked_at: Option<String>,
    pub last_status_code: Option<i64>,
    pub last_response_ms: Option<i64>,
    pub last_error: Option<String>,
    pub state_changed_at: Option<String>,
    /// The open outage ticket, e.g. "TICK00042".
    #[sqlx(skip)]
    pub ticket: Option<String>,
    #[serde(skip)]
    pub ticket_id: Option<i64>,
    /// The CI this check watches, e.g. "CI00003": its tickets get it.
    #[sqlx(skip)]
    pub ci: Option<String>,
    #[serde(skip)]
    pub ci_id: Option<i64>,
    pub ci_name: Option<String>,
    /// The CI is in maintenance: outages are logged on it, no tickets.
    pub ci_maintenance: bool,
    pub created_at: String,
}

const SELECT: &str = "
    SELECT id, name, url, enabled, interval_secs, timeout_secs, expected_status, failure_threshold,
           state, consecutive_failures, last_checked_at, last_status_code, last_response_ms,
           last_error, state_changed_at, ticket_id, ci_id,
           (SELECT name FROM cis WHERE cis.id = monitors.ci_id) AS ci_name,
           COALESCE((SELECT status = 'maintenance' FROM cis WHERE cis.id = monitors.ci_id), 0) AS ci_maintenance, created_at
    FROM monitors";

fn with_ticket(mut m: Monitor) -> Monitor {
    m.ticket = m.ticket_id.map(format_id);
    m.ci = m.ci_id.map(crate::cis::format_id);
    m
}

async fn fetch(db: &sqlx::SqlitePool, id: i64) -> AppResult<Monitor> {
    sqlx::query_as(&format!("{SELECT} WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .map(with_ticket)
        .ok_or(AppError::NotFound)
}

// ---------------------------------------------------------------------------
// Checking

/// The background checker. Cloned into `AppState` so "Check now" in the UI
/// shares its HTTP client and never runs alongside a scheduled check of the
/// same monitor (which would count one failure twice).
#[derive(Clone)]
pub struct Checker {
    http: reqwest::Client,
    in_flight: Arc<Mutex<HashSet<i64>>>,
}

/// Marks a monitor as being checked until dropped.
struct Claim {
    id: i64,
    in_flight: Arc<Mutex<HashSet<i64>>>,
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.in_flight.lock().unwrap().remove(&self.id);
    }
}

impl Checker {
    pub fn new() -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(5))
            .user_agent(concat!("OneTicket-HealthCheck/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Checker { http, in_flight: Default::default() })
    }

    /// None if this monitor is already being checked.
    fn claim(&self, id: i64) -> Option<Claim> {
        let mut set = self.in_flight.lock().unwrap();
        set.insert(id).then(|| Claim { id, in_flight: self.in_flight.clone() })
    }
}

/// Starts the loop that checks monitors as they fall due.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = start_due(&state).await {
                tracing::warn!("health checks: {e}");
            }
        }
    });
}

/// Starts a check of every enabled monitor whose interval has passed. Each runs
/// in its own task, so a slow URL doesn't hold up the others.
async fn start_due(state: &AppState) -> AppResult<()> {
    let due: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM monitors WHERE enabled = 1 AND (last_checked_at IS NULL
            OR unixepoch('now') - unixepoch(last_checked_at) >= interval_secs)",
    )
    .fetch_all(&state.db)
    .await?;
    for id in due {
        let Some(claim) = state.monitors.claim(id) else { continue };
        let state = state.clone();
        tokio::spawn(async move {
            if let Err(e) = check(&state, id).await {
                tracing::warn!("health check of monitor {id} failed to run: {e}");
            }
            drop(claim);
        });
    }
    Ok(())
}

/// What one request found.
struct Outcome {
    ok: bool,
    status: Option<i64>,
    ms: i64,
    error: Option<String>,
}

async fn probe(http: &reqwest::Client, m: &Monitor) -> Outcome {
    let started = Instant::now();
    let res = http.get(&m.url).timeout(Duration::from_secs(m.timeout_secs as u64)).send().await;
    let ms = started.elapsed().as_millis() as i64;
    match res {
        Err(e) if e.is_timeout() => {
            Outcome { ok: false, status: None, ms, error: Some(format!("no response within {} s", m.timeout_secs)) }
        }
        Err(e) => Outcome { ok: false, status: None, ms, error: Some(describe(&e)) },
        Ok(r) => {
            let code = r.status().as_u16() as i64;
            let ok = match m.expected_status {
                Some(want) => code == want,
                None => r.status().is_success(),
            };
            let error = (!ok).then(|| match m.expected_status {
                Some(want) => format!("expected HTTP {want}, got {code}"),
                None => format!("expected a 2xx response, got {code}"),
            });
            Outcome { ok, status: Some(code), ms, error }
        }
    }
}

/// A short reason for a failed request. reqwest's own message repeats the URL
/// and wraps the real cause in several layers, so use the innermost cause.
fn describe(e: &reqwest::Error) -> String {
    let mut root: &dyn std::error::Error = e;
    while let Some(next) = root.source() {
        root = next;
    }
    let cause = root.to_string();
    if e.is_connect() {
        format!("could not connect: {cause}")
    } else if e.is_redirect() {
        format!("too many redirects: {cause}")
    } else {
        cause
    }
}

/// Checks one monitor now and records the result, opening or resolving its
/// ticket if that changes whether it's up.
async fn check(state: &AppState, id: i64) -> AppResult<()> {
    let m = fetch(&state.db, id).await?;
    let outcome = probe(&state.monitors.http, &m).await;
    record(state, id, &outcome).await
}

async fn record(state: &AppState, id: i64, o: &Outcome) -> AppResult<()> {
    let mut tx = state.db.begin().await?;
    // Re-read inside the transaction: the monitor may have been edited or
    // deleted while the request was out.
    let Some(m) =
        sqlx::query_as::<_, Monitor>(&format!("{SELECT} WHERE id = ?")).bind(id).fetch_optional(&mut *tx).await?
    else {
        return Ok(());
    };
    crate::audit::set(&mut tx, crate::audit::Actor::System(&format!("URL check \"{}\"", m.name))).await?;

    let failures = if o.ok { 0 } else { m.consecutive_failures + 1 };
    let new_state = if o.ok {
        "up"
    } else if failures >= m.failure_threshold {
        "down"
    } else {
        // Not down yet: keep what it was until the threshold is reached.
        m.state.as_str()
    };
    let mut ticket_id = m.ticket_id;

    let maintenance = crate::cis::in_maintenance(&mut tx, m.ci_id).await?;
    if new_state == "down" && m.state != "down" && maintenance {
        // The CI is in maintenance: log it there, open or reopen nothing.
        let ci = m.ci_id.expect("maintenance needs a CI");
        let error = o.error.as_deref().unwrap_or("unknown");
        crate::cis::system_note(
            &mut tx,
            ci,
            &format!("URL check \"{}\": {} is down ({error}). No ticket opened: this CI is in maintenance.", m.name, m.url),
        )
        .await?;
        tracing::info!("monitor {} ({}) is down during maintenance: {error}", m.name, m.url);
    } else if new_state == "down" && m.state != "down" {
        ticket_id = Some(outage_ticket(&mut tx, &m, o, failures).await?);
        tracing::info!("monitor {} ({}) is down: {}", m.name, m.url, o.error.as_deref().unwrap_or(""));
    } else if new_state == "up" && m.state == "down" {
        if maintenance {
            let ci = m.ci_id.expect("maintenance needs a CI");
            crate::cis::system_note(&mut tx, ci, &format!("URL check \"{}\": {} is back up.", m.name, m.url)).await?;
        }
        // The link is kept: if it goes down again, the resolved ticket is
        // reopened rather than a new one opened.
        if let Some(tid) = ticket_id {
            if tickets::resolve(&mut tx, tid).await? {
                let note = format!(
                    "{} is back up: HTTP {} in {} ms. Resolved automatically by the health check.",
                    m.url,
                    o.status.unwrap_or_default(),
                    o.ms
                );
                sqlx::query("INSERT INTO ticket_notes (ticket_id, author_label, body) VALUES (?, 'Health check', ?)")
                    .bind(tid)
                    .bind(note)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tracing::info!("monitor {} ({}) is back up", m.name, m.url);
    }

    sqlx::query(
        "UPDATE monitors SET state = ?, consecutive_failures = ?,
                last_checked_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
                last_status_code = ?, last_response_ms = ?, last_error = ?, ticket_id = ?,
                state_changed_at = CASE WHEN state = ? THEN state_changed_at
                                        ELSE strftime('%Y-%m-%dT%H:%M:%SZ', 'now') END
         WHERE id = ?",
    )
    .bind(new_state)
    .bind(failures)
    .bind(o.status)
    .bind(o.ms)
    .bind(&o.error)
    .bind(ticket_id)
    .bind(new_state)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    if new_state != m.state {
        state.live.tickets_changed();
    }
    Ok(())
}

/// The ticket for an outage: the monitor's last ticket if it's still being
/// worked on (noted), reopened if it was resolved, or a new one if it was
/// closed or there is none. Never two open tickets per monitor.
async fn outage_ticket(tx: &mut sqlx::SqliteConnection, m: &Monitor, o: &Outcome, failures: i64) -> AppResult<i64> {
    let error = o.error.as_deref().unwrap_or("unknown");
    let (tid, text) = match tickets::outage_ticket(tx, m.ticket_id).await? {
        tickets::Outage::Active(tid) => (tid, format!("{} is down again: {error}", m.url)),
        tickets::Outage::Reopened(tid) => {
            (tid, format!("{} is down again: {error}. Reopened by the health check.", m.url))
        }
        tickets::Outage::New => {
            let tid = new_ticket(tx, m, error, failures).await?;
            link_ci(tx, m, tid).await?;
            return Ok(tid);
        }
    };
    link_ci(tx, m, tid).await?;
    sqlx::query("INSERT INTO ticket_notes (ticket_id, author_label, body) VALUES (?, 'Health check', ?)")
        .bind(tid)
        .bind(text)
        .execute(&mut *tx)
        .await?;
    Ok(tid)
}

/// Adds the monitor's CI to its outage ticket (unless the CI is retired).
async fn link_ci(tx: &mut sqlx::SqliteConnection, m: &Monitor, ticket_id: i64) -> AppResult<()> {
    if let Some(ci) = m.ci_id {
        crate::cis::link_to_ticket(tx, ticket_id, ci).await?;
    }
    Ok(())
}

async fn new_ticket(tx: &mut sqlx::SqliteConnection, m: &Monitor, error: &str, failures: i64) -> AppResult<i64> {
    let title = format!("{} is down", m.name);
    let description = format!(
        "The health check for {url} failed {failures} times in a row.\n\n\
         Last error: {error}\n\n\
         This ticket is resolved automatically when {url} responds normally again.",
        url = m.url,
    );
    // Opened by the hidden system user, not the admin who added the check
    // (whose account may be gone).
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

// ---------------------------------------------------------------------------
// Admin API

#[derive(Deserialize)]
pub struct Settings {
    pub interval_secs: Option<i64>,
    pub timeout_secs: Option<i64>,
    pub expected_status: Option<i64>,
    pub failure_threshold: Option<i64>,
}

struct Checked {
    interval: i64,
    timeout: i64,
    expected: Option<i64>,
    threshold: i64,
}

fn validate(interval: i64, timeout: i64, expected: Option<i64>, threshold: i64) -> AppResult<Checked> {
    if !(MIN_INTERVAL..=MAX_INTERVAL).contains(&interval) {
        return Err(AppError::BadRequest(format!(
            "the interval must be between {MIN_INTERVAL} and {MAX_INTERVAL} seconds"
        )));
    }
    if !(1..=MAX_TIMEOUT).contains(&timeout) || timeout > interval {
        return Err(AppError::BadRequest(format!(
            "the timeout must be between 1 and {MAX_TIMEOUT} seconds, and no longer than the interval"
        )));
    }
    if let Some(s) = expected {
        if !(100..=599).contains(&s) {
            return Err(AppError::BadRequest("the expected status must be an HTTP status, 100 to 599".into()));
        }
    }
    if !(1..=MAX_THRESHOLD).contains(&threshold) {
        return Err(AppError::BadRequest(format!("failures before down must be between 1 and {MAX_THRESHOLD}")));
    }
    Ok(Checked { interval, timeout, expected, threshold })
}

/// Trims and checks a URL; only http and https can be checked.
fn parse_url(s: &str) -> AppResult<url::Url> {
    let u =
        url::Url::parse(s.trim()).map_err(|_| AppError::BadRequest(format!("'{}' is not a valid URL", s.trim())))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(AppError::BadRequest(format!("'{u}' must be an http:// or https:// URL")));
    }
    Ok(u)
}

/// A name for a new monitor: the host, plus the path if there is one.
fn default_name(u: &url::Url) -> String {
    let host = u.host_str().unwrap_or_default();
    match u.path() {
        "" | "/" => host.to_string(),
        p => format!("{host}{}", p.trim_end_matches('/')),
    }
}

async fn list(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<Monitor>>> {
    require_admin(&me)?;
    let rows: Vec<Monitor> =
        sqlx::query_as(&format!("{SELECT} ORDER BY name COLLATE NOCASE, id")).fetch_all(&state.db).await?;
    Ok(Json(rows.into_iter().map(with_ticket).collect()))
}

#[derive(Deserialize)]
pub struct NewMonitors {
    /// One or more URLs; each becomes its own monitor with these settings.
    /// An entry may hold several URLs separated by spaces or newlines.
    pub urls: Vec<String>,
    #[serde(flatten)]
    pub settings: Settings,
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<NewMonitors>,
) -> AppResult<Json<Vec<Monitor>>> {
    require_admin(&me)?;
    let s = &req.settings;
    let c = validate(
        s.interval_secs.unwrap_or(60),
        s.timeout_secs.unwrap_or(10),
        s.expected_status,
        s.failure_threshold.unwrap_or(3),
    )?;
    let urls: Vec<url::Url> = req
        .urls
        .iter()
        .flat_map(|u| u.split_whitespace()) // also accept one pasted block
        .map(parse_url)
        .collect::<AppResult<_>>()?;
    if urls.is_empty() {
        return Err(AppError::BadRequest("paste at least one URL".into()));
    }

    let mut tx = state.db.begin().await?;
    let mut ids = Vec::new();
    for u in &urls {
        let id = sqlx::query(
            "INSERT INTO monitors (name, url, interval_secs, timeout_secs, expected_status, failure_threshold, created_by)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(default_name(u))
        .bind(u.as_str())
        .bind(c.interval)
        .bind(c.timeout)
        .bind(c.expected)
        .bind(c.threshold)
        .bind(me.id)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        ids.push(id);
    }
    tx.commit().await?;

    let mut out = Vec::new();
    for id in ids {
        out.push(fetch(&state.db, id).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct UpdateMonitor {
    pub name: Option<String>,
    pub url: Option<String>,
    pub enabled: Option<bool>,
    pub interval_secs: Option<i64>,
    pub timeout_secs: Option<i64>,
    /// `Some(None)` (JSON null) means any 2xx.
    #[serde(default, deserialize_with = "double_option")]
    pub expected_status: Option<Option<i64>>,
    pub failure_threshold: Option<i64>,
    /// The CI this check watches ("CI00003"); null for none.
    #[serde(default, deserialize_with = "double_option")]
    pub ci_id: Option<Option<String>>,
}

fn double_option<'de, D, T>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(de).map(Some)
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateMonitor>,
) -> AppResult<Json<Monitor>> {
    require_admin(&me)?;
    let cur = fetch(&state.db, id).await?;
    let name = req.name.as_deref().map(str::trim).unwrap_or(&cur.name).to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("the name cannot be empty".into()));
    }
    let url = match req.url.as_deref() {
        Some(u) => parse_url(u)?.to_string(),
        None => cur.url.clone(),
    };
    let c = validate(
        req.interval_secs.unwrap_or(cur.interval_secs),
        req.timeout_secs.unwrap_or(cur.timeout_secs),
        req.expected_status.unwrap_or(cur.expected_status),
        req.failure_threshold.unwrap_or(cur.failure_threshold),
    )?;
    let enabled = req.enabled.unwrap_or(cur.enabled);
    let ci_id = match &req.ci_id {
        None => cur.ci_id,
        Some(None) => None,
        Some(Some(raw)) if raw.trim().is_empty() => None,
        Some(Some(raw)) => {
            let ci = crate::cis::parse_id(raw).ok_or_else(|| AppError::BadRequest(format!("{raw} isn't a Configuration Item ID")))?;
            let status: Option<String> =
                sqlx::query_scalar("SELECT status FROM cis WHERE id = ?").bind(ci).fetch_optional(&state.db).await?;
            match status.as_deref() {
                None => return Err(AppError::BadRequest(format!("{raw} does not exist"))),
                // A retired CI it already had may stay.
                Some("retired") if cur.ci_id != Some(ci) => {
                    return Err(AppError::BadRequest(format!("{raw} is retired")))
                }
                _ => Some(ci),
            }
        }
    };

    // A new URL starts counting failures afresh and is checked straight away.
    // Its state and any open ticket stay, so recovery still resolves it.
    let url_changed = url != cur.url;
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    sqlx::query(
        "UPDATE monitors SET name = ?, url = ?, enabled = ?, interval_secs = ?, timeout_secs = ?,
                expected_status = ?, failure_threshold = ?, ci_id = ?,
                consecutive_failures = CASE WHEN ? THEN 0 ELSE consecutive_failures END,
                last_checked_at = CASE WHEN ? THEN NULL ELSE last_checked_at END,
                updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?",
    )
    .bind(name)
    .bind(url)
    .bind(enabled)
    .bind(c.interval)
    .bind(c.timeout)
    .bind(c.expected)
    .bind(c.threshold)
    .bind(ci_id)
    .bind(url_changed)
    .bind(url_changed)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(fetch(&state.db, id).await?))
}

/// Deleting a monitor leaves its ticket as it is.
async fn delete(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<()> {
    require_admin(&me)?;
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    let r = sqlx::query("DELETE FROM monitors WHERE id = ?").bind(id).execute(&mut *tx).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Runs a check right away (it counts like a scheduled one) and returns the
/// monitor as it now stands.
async fn check_now(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<Monitor>> {
    require_admin(&me)?;
    fetch(&state.db, id).await?;
    let Some(claim) = state.monitors.claim(id) else {
        return Err(AppError::Conflict("a check of this URL is already running".into()));
    };
    let res = check(&state, id).await;
    drop(claim);
    res?;
    Ok(Json(fetch(&state.db, id).await?))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", patch(update).delete(delete))
        .route("/{id}/check", post(check_now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_urls() {
        let n = |s: &str| default_name(&parse_url(s).unwrap());
        assert_eq!(n("https://example.com"), "example.com");
        assert_eq!(n("https://example.com/"), "example.com");
        assert_eq!(n("https://example.com/api/health/"), "example.com/api/health");
    }

    #[test]
    fn only_http_urls() {
        assert!(parse_url(" https://example.com ").is_ok());
        assert!(parse_url("http://10.0.0.1:8080/health").is_ok());
        assert!(parse_url("ftp://example.com").is_err());
        assert!(parse_url("example.com").is_err());
    }

    #[test]
    fn validates_settings() {
        assert!(validate(60, 10, None, 3).is_ok());
        assert!(validate(60, 10, Some(204), 1).is_ok());
        assert!(validate(5, 1, None, 3).is_err()); // interval too short
        assert!(validate(30, 45, None, 3).is_err()); // timeout longer than interval
        assert!(validate(60, 10, Some(42), 3).is_err()); // not an HTTP status
        assert!(validate(60, 10, None, 0).is_err()); // threshold
    }
}
