//! Recurring tickets: templates that open a ticket on a schedule, e.g.
//! monthly patching (migration 0050). Admins manage them in Settings.
//!
//! A schedule is a local time in a time zone, on days counted from a start
//! date. The ticket and the schedule's next date are saved in one transaction
//! (`tickets::Origin::Recurring`), so a restart neither skips nor repeats one.
//! If OneTicket was off when tickets were due, it opens one, not one for each
//! date it missed.

use std::{collections::HashMap, time::Duration};

use axum::{
    extract::{Path, State},
    routing::{get, post, put},
    Json, Router,
};
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, SecondsFormat, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::CurrentUser,
    cis,
    error::{AppError, AppResult},
    tickets::{self, CreateTicket, Origin},
    users::{require_admin, User},
    AppState,
};

/// How often due templates are looked for.
const EVERY: Duration = Duration::from_secs(30);
/// How many coming dates the API shows.
const UPCOMING: usize = 3;

/// When tickets are opened.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Schedule {
    /// day, week or month.
    pub unit: String,
    /// Every this many units, counted from `start_on`.
    #[serde(default = "one")]
    pub every: i64,
    /// Weekly: ISO weekdays, 1 (Monday) to 7 (Sunday).
    #[serde(default)]
    pub weekdays: Vec<u32>,
    /// Monthly: 1 to 31; in a shorter month, its last day.
    pub month_day: Option<u32>,
    /// The first date it can happen on (YYYY-MM-DD).
    pub start_on: String,
    /// Local time (HH:MM).
    pub at_time: String,
    /// IANA name, e.g. Europe/London.
    pub timezone: String,
}

fn one() -> i64 {
    1
}

/// A checked schedule.
struct Rule {
    unit: Unit,
    start: NaiveDate,
    time: NaiveTime,
    tz: Tz,
}

enum Unit {
    Day(i64),
    Week(i64, Vec<u32>),
    Month(i64, u32),
}

fn last_day(d: NaiveDate) -> u32 {
    (28..=31).rev().find(|&n| d.with_day(n).is_some()).unwrap_or(28)
}

impl Schedule {
    fn rule(&self) -> AppResult<Rule> {
        let bad = |m: &str| AppError::BadRequest(m.to_string());
        let max = match self.unit.as_str() {
            "day" => 365,
            "week" => 52,
            "month" => 24,
            _ => return Err(bad("unit must be day, week or month")),
        };
        if !(1..=max).contains(&self.every) {
            return Err(AppError::BadRequest(format!("every must be 1 to {max} for {}s", self.unit)));
        }
        let unit = match self.unit.as_str() {
            "day" => Unit::Day(self.every),
            "week" => {
                if self.weekdays.is_empty() || self.weekdays.iter().any(|d| !(1..=7).contains(d)) {
                    return Err(bad("pick at least one weekday, 1 (Monday) to 7 (Sunday)"));
                }
                Unit::Week(self.every, self.weekdays.clone())
            }
            _ => match self.month_day {
                Some(d @ 1..=31) => Unit::Month(self.every, d),
                _ => return Err(bad("month_day must be 1 to 31")),
            },
        };
        let start = NaiveDate::parse_from_str(&self.start_on, "%Y-%m-%d")
            .ok()
            .filter(|d| (2000..=2200).contains(&d.year()))
            .ok_or_else(|| bad("start_on must be a date (YYYY-MM-DD)"))?;
        Ok(Rule {
            unit,
            start,
            time: NaiveTime::parse_from_str(&self.at_time, "%H:%M").map_err(|_| bad("at_time must be a time (HH:MM)"))?,
            tz: self.timezone.parse().map_err(|_| AppError::BadRequest(format!("unknown time zone {}", self.timezone)))?,
        })
    }
}

impl Rule {
    fn falls_on(&self, d: NaiveDate) -> bool {
        if d < self.start {
            return false;
        }
        match &self.unit {
            Unit::Day(n) => (d - self.start).num_days() % n == 0,
            Unit::Week(n, days) => {
                let monday = |x: NaiveDate| x - Days::new(x.weekday().num_days_from_monday() as u64);
                let weeks = (monday(d) - monday(self.start)).num_days() / 7;
                weeks % n == 0 && days.contains(&d.weekday().number_from_monday())
            }
            Unit::Month(n, day) => {
                let months = i64::from(d.year() - self.start.year()) * 12 + i64::from(d.month()) - i64::from(self.start.month());
                months % n == 0 && d.day() == (*day).min(last_day(d))
            }
        }
    }

    /// The time on that date in UTC. A time skipped when the clocks go
    /// forward becomes the same time an hour later; of a repeated one, the
    /// first counts.
    fn instant(&self, d: NaiveDate) -> Option<DateTime<Utc>> {
        let local = d.and_time(self.time);
        self.tz
            .from_local_datetime(&local)
            .earliest()
            .or_else(|| self.tz.from_local_datetime(&(local + TimeDelta::hours(1))).earliest())
            .map(|t| t.with_timezone(&Utc))
    }

    /// The first `count` times after `after`.
    fn upcoming(&self, after: DateTime<Utc>, count: usize) -> Vec<DateTime<Utc>> {
        // A day early: the instant decides, not the date.
        let from = (after.with_timezone(&self.tz).date_naive() - Days::new(1)).max(self.start);
        from.iter_days()
            // The longest gap is 24 months, plus the part month it starts in.
            .take(count * 800)
            .filter(|d| self.falls_on(*d))
            .filter_map(|d| self.instant(d))
            .filter(|t| *t > after)
            .take(count)
            .collect()
    }
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    title: String,
    description: String,
    impact: String,
    degradation: String,
    assignment_group_id: Option<i64>,
    assignment_group: Option<String>,
    unit: String,
    every: i64,
    weekdays: String,
    month_day: Option<u32>,
    start_on: String,
    at_time: String,
    timezone: String,
    enabled: bool,
    next_at: Option<String>,
    last_at: Option<String>,
    last_ticket_id: Option<i64>,
    last_error: Option<String>,
}

const SELECT: &str = "SELECT r.id, r.title, r.description, r.impact, r.degradation, r.assignment_group_id,
    g.name AS assignment_group, r.unit, r.every, r.weekdays, r.month_day, r.start_on, r.at_time, r.timezone,
    r.enabled, r.next_at, r.last_at, r.last_ticket_id, r.last_error
    FROM recurring_tickets r LEFT JOIN groups g ON g.id = r.assignment_group_id";

impl Row {
    fn schedule(&self) -> Schedule {
        Schedule {
            unit: self.unit.clone(),
            every: self.every,
            weekdays: serde_json::from_str(&self.weekdays).unwrap_or_default(),
            month_day: self.month_day,
            start_on: self.start_on.clone(),
            at_time: self.at_time.clone(),
            timezone: self.timezone.clone(),
        }
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Contact {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
}

#[derive(Serialize)]
pub struct Ci {
    pub id: String,
    pub name: String,
    pub status: String,
}

#[derive(Serialize)]
pub struct Recurring {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub impact: String,
    pub degradation: String,
    pub assignment_group_id: Option<i64>,
    pub assignment_group: Option<String>,
    pub contacts: Vec<Contact>,
    pub cis: Vec<Ci>,
    pub schedule: Schedule,
    pub enabled: bool,
    /// The next times a ticket is opened (UTC); empty while off.
    pub upcoming: Vec<String>,
    pub last_at: Option<String>,
    pub last_ticket: Option<String>,
    pub last_error: Option<String>,
}

async fn load_cis(db: &SqlitePool, id: i64) -> AppResult<Vec<Ci>> {
    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT c.id, c.name, c.status FROM recurring_ticket_cis rc JOIN cis c ON c.id = rc.ci_id
         WHERE rc.recurring_id = ? ORDER BY rc.position",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(id, name, status)| Ci { id: cis::format_id(id), name, status }).collect())
}

async fn load_contacts(db: &SqlitePool, id: i64) -> AppResult<Vec<Contact>> {
    Ok(sqlx::query_as(
        "SELECT c.id, c.name, c.email FROM recurring_ticket_contacts rc JOIN contacts c ON c.id = rc.contact_id
         WHERE rc.recurring_id = ? ORDER BY rc.position",
    )
    .bind(id)
    .fetch_all(db)
    .await?)
}

async fn row(db: &SqlitePool, id: i64) -> AppResult<Row> {
    sqlx::query_as(&format!("{SELECT} WHERE r.id = ?")).bind(id).fetch_optional(db).await?.ok_or(AppError::NotFound)
}

async fn full(db: &SqlitePool, r: Row) -> AppResult<Recurring> {
    let schedule = r.schedule();
    // The saved date first: it can be in the past for a moment, when due.
    let mut upcoming: Vec<String> = r.next_at.iter().cloned().collect();
    if let Some(next) = r.next_at.as_deref().and_then(|t| t.parse::<DateTime<Utc>>().ok()) {
        upcoming.extend(schedule.rule()?.upcoming(next, UPCOMING - 1).into_iter().map(iso));
    }
    Ok(Recurring {
        contacts: load_contacts(db, r.id).await?,
        cis: load_cis(db, r.id).await?,
        id: r.id,
        title: r.title,
        description: r.description,
        impact: r.impact,
        degradation: r.degradation,
        assignment_group_id: r.assignment_group_id,
        assignment_group: r.assignment_group,
        schedule,
        enabled: r.enabled,
        upcoming,
        last_at: r.last_at,
        last_ticket: r.last_ticket_id.map(tickets::format_id),
        last_error: r.last_error,
    })
}

#[derive(Deserialize)]
pub struct Input {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub impact: Option<String>,
    pub degradation: Option<String>,
    pub assignment_group_id: Option<i64>,
    #[serde(default)]
    pub contact_ids: Vec<i64>,
    #[serde(default)]
    pub ci_ids: Vec<String>,
    pub schedule: Schedule,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// Adds a template, or replaces template `id`. The next date is worked out
/// from now, so saving never opens a ticket for a time already past.
async fn save(state: &AppState, id: Option<i64>, input: Input) -> AppResult<i64> {
    let db = &state.db;
    let title = input.title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(AppError::BadRequest("the short description must be 1 to 200 characters".into()));
    }
    let impact = input.impact.as_deref().unwrap_or("one");
    let degradation = input.degradation.as_deref().unwrap_or("minor");
    crate::priority::check_impact(impact)?;
    crate::priority::check_degradation(degradation)?;
    // What the template already has may stay, as on a ticket: a CI retired
    // or a group changed since.
    let (keep_group, keep_cis) = match id {
        Some(id) => (row(db, id).await?.assignment_group_id, saved_ci_ids(db, id).await?),
        None => (None, Vec::new()),
    };
    tickets::check_assignment(db, input.assignment_group_id, None, keep_group).await?;
    let contacts = tickets::check_contacts(state, &input.contact_ids).await?;
    let cis = tickets::check_cis(db, &input.ci_ids, &keep_cis).await?;
    let s = &input.schedule;
    let next = s.rule()?.upcoming(Utc::now(), 1).first().copied().map(iso);
    let mut weekdays = if s.unit == "week" { s.weekdays.clone() } else { Vec::new() };
    weekdays.sort_unstable();
    weekdays.dedup();

    let mut tx = db.begin().await?;
    let id = match id {
        Some(id) => id,
        None => sqlx::query(
            "INSERT INTO recurring_tickets (title, unit, start_on, at_time, timezone) VALUES ('', 'day', '', '', '')",
        )
        .execute(&mut *tx)
        .await?
        .last_insert_rowid(),
    };
    sqlx::query(
        "UPDATE recurring_tickets SET title = ?, description = ?, impact = ?, degradation = ?, assignment_group_id = ?,
           unit = ?, every = ?, weekdays = ?, month_day = ?, start_on = ?, at_time = ?, timezone = ?, enabled = ?,
           next_at = ?, last_error = NULL, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?",
    )
    .bind(title)
    .bind(&input.description)
    .bind(impact)
    .bind(degradation)
    .bind(input.assignment_group_id)
    .bind(&s.unit)
    .bind(s.every)
    .bind(serde_json::to_string(&weekdays).unwrap_or_default())
    .bind(s.month_day.filter(|_| s.unit == "month"))
    .bind(&s.start_on)
    .bind(&s.at_time)
    .bind(&s.timezone)
    .bind(input.enabled)
    .bind(next.filter(|_| input.enabled))
    .bind(id)
    .execute(&mut *tx)
    .await?;
    for (table, column, ids) in
        [("recurring_ticket_contacts", "contact_id", &contacts), ("recurring_ticket_cis", "ci_id", &cis)]
    {
        sqlx::query(&format!("DELETE FROM {table} WHERE recurring_id = ?")).bind(id).execute(&mut *tx).await?;
        for (position, other) in ids.iter().enumerate() {
            sqlx::query(&format!("INSERT INTO {table} (recurring_id, {column}, position) VALUES (?, ?, ?)"))
                .bind(id)
                .bind(other)
                .bind(position as i64)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(id)
}

async fn saved_ci_ids(db: &SqlitePool, id: i64) -> AppResult<Vec<i64>> {
    Ok(sqlx::query_scalar("SELECT ci_id FROM recurring_ticket_cis WHERE recurring_id = ?").bind(id).fetch_all(db).await?)
}

/// What {{date}} and the like stand for on that date.
fn placeholders(on: NaiveDate) -> HashMap<String, String> {
    [("date", "%Y-%m-%d"), ("month", "%B %Y"), ("week", "%G-W%V"), ("year", "%Y")]
        .into_iter()
        .map(|(key, format)| (key.to_string(), on.format(format).to_string()))
        .collect()
}

/// Opens a ticket from the template. `due` is the date it is for; without
/// one it is opened by hand, now, and the schedule stays as it is.
async fn open(state: &AppState, r: &Row, by: &User, due: Option<&str>) -> AppResult<i64> {
    let rule = r.schedule().rule()?;
    let now = Utc::now();
    let when = due.and_then(|t| t.parse::<DateTime<Utc>>().ok()).unwrap_or(now);
    let values = placeholders(when.with_timezone(&rule.tz).date_naive());
    let title: String = crate::portal::fill(&r.title, &values).chars().take(200).collect();
    // The ticket matters more than its details: a CI retired since is left
    // out, and a group that no longer takes tickets gives the default group.
    let cis = load_cis(&state.db, r.id).await?;
    let group: Option<i64> = sqlx::query_scalar("SELECT id FROM groups WHERE id = ? AND is_assignment = 1")
        .bind(r.assignment_group_id)
        .fetch_optional(&state.db)
        .await?;
    let req = CreateTicket {
        description: crate::portal::fill(&r.description, &values),
        impact: Some(r.impact.clone()),
        degradation: Some(r.degradation.clone()),
        priority: None,
        parent_id: None,
        assignee_id: None,
        assignment_group_id: group.map(Some),
        contact_ids: load_contacts(&state.db, r.id).await?.into_iter().map(|c| c.id).collect(),
        ci_ids: cis.into_iter().filter(|c| c.status != "retired").map(|c| c.id).collect(),
        title,
    };
    let advance = due.map(|due| (due.to_string(), rule.upcoming(now, 1).first().copied().map(iso)));
    tickets::create_ticket(state, by, req, Origin::Recurring { id: r.id, advance }).await
}

/// Opens a ticket for every template that is due. Returns how many.
pub async fn open_due(state: &AppState) -> AppResult<usize> {
    let due: Vec<Row> = sqlx::query_as(&format!("{SELECT} WHERE r.enabled AND r.next_at <= ? ORDER BY r.next_at, r.id"))
        .bind(iso(Utc::now()))
        .fetch_all(&state.db)
        .await?;
    if due.is_empty() {
        return Ok(0);
    }
    let system = User::system(&state.db).await?;
    let mut opened = 0;
    for r in &due {
        match open(state, r, &system, r.next_at.as_deref()).await {
            Ok(id) => {
                tracing::info!("opened {} from recurring ticket {}", tickets::format_id(id), r.id);
                opened += 1;
            }
            // Changed or turned off while its ticket was being opened.
            Err(AppError::Conflict(_)) => {}
            Err(e) => {
                // Still due, so it is tried again. One bad template must not
                // hold up the others.
                tracing::error!("recurring ticket {} failed: {e:?}", r.id);
                sqlx::query("UPDATE recurring_tickets SET last_error = ? WHERE id = ?")
                    .bind(e.to_string())
                    .bind(r.id)
                    .execute(&state.db)
                    .await?;
            }
        }
    }
    if opened > 0 {
        state.live.tickets_changed();
    }
    Ok(opened)
}

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(EVERY);
        loop {
            tick.tick().await;
            if let Err(e) = open_due(&state).await {
                tracing::error!("opening recurring tickets failed: {e:?}");
            }
        }
    });
}

/// GET /api/recurring-tickets (admin): by next date, those that are off last.
async fn list(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<Recurring>>> {
    require_admin(&me)?;
    let rows: Vec<Row> = sqlx::query_as(&format!("{SELECT} ORDER BY r.next_at IS NULL, r.next_at, r.id"))
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(full(&state.db, r).await?);
    }
    Ok(Json(out))
}

/// POST /api/recurring-tickets (admin)
async fn create(State(state): State<AppState>, CurrentUser(me): CurrentUser, Json(input): Json<Input>) -> AppResult<Json<Recurring>> {
    require_admin(&me)?;
    let id = save(&state, None, input).await?;
    Ok(Json(full(&state.db, row(&state.db, id).await?).await?))
}

/// PUT /api/recurring-tickets/{id} (admin): replaces the template.
async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<Input>,
) -> AppResult<Json<Recurring>> {
    require_admin(&me)?;
    save(&state, Some(id), input).await?;
    Ok(Json(full(&state.db, row(&state.db, id).await?).await?))
}

/// DELETE /api/recurring-tickets/{id} (admin). Its tickets stay.
async fn remove(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<()> {
    require_admin(&me)?;
    let gone = sqlx::query("DELETE FROM recurring_tickets WHERE id = ?").bind(id).execute(&state.db).await?;
    if gone.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

#[derive(Serialize)]
struct Opened {
    id: String,
}

/// POST /api/recurring-tickets/{id}/run (admin): opens a ticket now, as you.
async fn run(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<Json<Opened>> {
    require_admin(&me)?;
    let ticket = open(&state, &row(&state.db, id).await?, &me, None).await?;
    Ok(Json(Opened { id: tickets::format_id(ticket) }))
}

/// Mounted at /api/recurring-tickets.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", put(update).delete(remove))
        .route("/{id}/run", post(run))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn schedule(unit: &str, every: i64, start_on: &str) -> Schedule {
        Schedule {
            unit: unit.into(),
            every,
            weekdays: vec![],
            month_day: None,
            start_on: start_on.into(),
            at_time: "09:00".into(),
            timezone: "Europe/London".into(),
        }
    }

    fn next(s: &Schedule, after: &str, count: usize) -> Vec<String> {
        s.rule().unwrap().upcoming(after.parse().unwrap(), count).into_iter().map(iso).collect()
    }

    #[test]
    fn days_count_from_the_start() {
        let s = schedule("day", 3, "2026-01-01");
        assert_eq!(next(&s, "2025-12-01T00:00:00Z", 2), ["2026-01-01T09:00:00Z", "2026-01-04T09:00:00Z"]);
        // Exactly when one is due, the next one is the one after.
        assert_eq!(next(&s, "2026-01-01T09:00:00Z", 1), ["2026-01-04T09:00:00Z"]);
        assert_eq!(next(&s, "2026-01-01T08:59:59Z", 1), ["2026-01-01T09:00:00Z"]);
    }

    #[test]
    fn weeks_on_picked_days() {
        // 2026-01-07 is a Wednesday: that week's Monday is before the start.
        let s = Schedule { weekdays: vec![1, 5], ..schedule("week", 2, "2026-01-07") };
        assert_eq!(
            next(&s, "2026-01-01T00:00:00Z", 3),
            ["2026-01-09T09:00:00Z", "2026-01-19T09:00:00Z", "2026-01-23T09:00:00Z"]
        );
    }

    #[test]
    fn months_shorter_than_the_day() {
        let s = Schedule { month_day: Some(31), ..schedule("month", 1, "2027-12-01") };
        assert_eq!(
            next(&s, "2028-01-01T00:00:00Z", 3),
            ["2028-01-31T09:00:00Z", "2028-02-29T09:00:00Z", "2028-03-31T08:00:00Z"]
        );
        let s = Schedule { month_day: Some(1), ..schedule("month", 24, "2026-01-15") };
        // January 2026's day is before the start, so the first is two years on.
        assert_eq!(next(&s, "2026-01-15T00:00:00Z", 2), ["2028-01-01T09:00:00Z", "2030-01-01T09:00:00Z"]);
    }

    #[test]
    fn local_time_across_clock_changes() {
        let s = schedule("day", 1, "2026-01-01");
        assert_eq!(next(&s, "2026-03-28T00:00:00Z", 2), ["2026-03-28T09:00:00Z", "2026-03-29T08:00:00Z"]);
        // 01:30 doesn't exist on 29 March and happens twice on 25 October.
        let s = Schedule { at_time: "01:30".into(), ..s };
        assert_eq!(next(&s, "2026-03-28T12:00:00Z", 2), ["2026-03-29T01:30:00Z", "2026-03-30T00:30:00Z"]);
        assert_eq!(next(&s, "2026-10-24T12:00:00Z", 2), ["2026-10-25T00:30:00Z", "2026-10-26T01:30:00Z"]);
        // Far from UTC, where the local date differs.
        let s = Schedule { timezone: "Pacific/Auckland".into(), ..schedule("day", 1, "2026-01-01") };
        assert_eq!(next(&s, "2026-01-01T00:00:00Z", 1), ["2026-01-01T20:00:00Z"]);
    }

    #[test]
    fn rejects_bad_schedules() {
        let ok = schedule("day", 1, "2026-01-01");
        assert!(ok.rule().is_ok());
        for bad in [
            schedule("year", 1, "2026-01-01"),
            schedule("day", 0, "2026-01-01"),
            schedule("month", 25, "2026-01-01"),
            schedule("week", 1, "2026-01-01"),
            schedule("month", 1, "2026-01-01"),
            schedule("day", 1, "2026-02-30"),
            Schedule { weekdays: vec![8], ..schedule("week", 1, "2026-01-01") },
            Schedule { at_time: "25:00".into(), ..ok.clone() },
            Schedule { timezone: "Mars/Base".into(), ..ok.clone() },
        ] {
            assert!(matches!(bad.rule(), Err(AppError::BadRequest(_))), "{bad:?}");
        }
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

    async fn insert(db: &SqlitePool, sql: &str) -> i64 {
        sqlx::query(sql).execute(db).await.unwrap().last_insert_rowid()
    }

    fn input(title: &str) -> Input {
        Input {
            title: title.into(),
            description: "For {{date}}, {{other}}".into(),
            impact: Some("team".into()),
            degradation: None,
            assignment_group_id: None,
            contact_ids: vec![],
            ci_ids: vec![],
            schedule: schedule("day", 1, "2026-01-01"),
            enabled: true,
        }
    }

    async fn make_due(db: &SqlitePool, id: i64) {
        sqlx::query("UPDATE recurring_tickets SET next_at = '2026-02-03T09:00:00Z' WHERE id = ?").bind(id).execute(db).await.unwrap();
    }

    #[tokio::test]
    async fn opens_one_ticket_when_due() {
        let st = state().await;
        let db = &st.db;
        let group = insert(db, "INSERT INTO groups (name, is_assignment) VALUES ('Servers', 1)").await;
        let contact = insert(db, "INSERT INTO contacts (name) VALUES ('Ann')").await;
        let kind: i64 = sqlx::query_scalar("SELECT id FROM ci_kinds LIMIT 1").fetch_one(db).await.unwrap();
        let web = insert(db, &format!("INSERT INTO cis (name, kind_id) VALUES ('web', {kind})")).await;
        let old = insert(db, &format!("INSERT INTO cis (name, kind_id) VALUES ('old', {kind})")).await;
        let id = save(
            &st,
            None,
            Input {
                assignment_group_id: Some(group),
                contact_ids: vec![contact],
                ci_ids: vec![cis::format_id(web), cis::format_id(old)],
                ..input("Patching {{month}}")
            },
        )
        .await
        .unwrap();
        // Saving opens nothing, whatever the start date.
        assert_eq!(open_due(&st).await.unwrap(), 0);

        sqlx::query("UPDATE cis SET status = 'retired' WHERE id = ?").bind(old).execute(db).await.unwrap();
        make_due(db, id).await;
        assert_eq!(open_due(&st).await.unwrap(), 1);
        // Months of missed dates still give one ticket.
        assert_eq!(open_due(&st).await.unwrap(), 0);

        let r = full(db, row(db, id).await.unwrap()).await.unwrap();
        assert!(r.upcoming[0] > iso(Utc::now()) && r.upcoming.len() == 3);
        let ticket = tickets::parse_id(r.last_ticket.as_deref().unwrap()).unwrap();
        let (title, description, g, impact): (String, String, Option<i64>, String) =
            sqlx::query_as("SELECT title, description, assignment_group_id, impact FROM tickets WHERE id = ?")
                .bind(ticket)
                .fetch_one(db)
                .await
                .unwrap();
        assert_eq!((title.as_str(), description.as_str()), ("Patching February 2026", "For 2026-02-03, {{other}}"));
        assert_eq!((g, impact.as_str()), (Some(group), "team"));
        let linked: Vec<i64> = sqlx::query_scalar("SELECT ci_id FROM ticket_cis WHERE ticket_id = ?").bind(ticket).fetch_all(db).await.unwrap();
        assert_eq!(linked, [web], "the retired CI is left out");
        let contacts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ticket_contacts WHERE ticket_id = ?").bind(ticket).fetch_one(db).await.unwrap();
        assert_eq!(contacts, 1);
        // Editing keeps the CI that was retired.
        let again = Input { ci_ids: vec![cis::format_id(old)], ..input("x") };
        assert!(save(&st, Some(id), again).await.is_ok());
        assert!(save(&st, None, Input { ci_ids: vec![cis::format_id(old)], ..input("x") }).await.is_err());
    }

    #[tokio::test]
    async fn off_by_hand_and_changed() {
        let st = state().await;
        let db = &st.db;
        let off = save(&st, None, Input { enabled: false, ..input("Off") }).await.unwrap();
        let r = row(db, off).await.unwrap();
        assert!(r.next_at.is_none());
        let system = User::system(db).await.unwrap();
        // By hand works while off, and leaves the schedule alone.
        open(&st, &r, &system, None).await.unwrap();
        let r = row(db, off).await.unwrap();
        assert!(r.next_at.is_none() && r.last_ticket_id.is_some());

        // Changed between finding it due and opening its ticket: no ticket.
        let on = save(&st, None, input("On")).await.unwrap();
        make_due(db, on).await;
        let stale = row(db, on).await.unwrap();
        save(&st, Some(on), input("On")).await.unwrap();
        let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets").fetch_one(db).await.unwrap();
        assert!(matches!(open(&st, &stale, &system, stale.next_at.as_deref()).await, Err(AppError::Conflict(_))));
        let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets").fetch_one(db).await.unwrap();
        assert_eq!(before, after);
    }

    #[tokio::test]
    async fn a_broken_one_doesnt_stop_the_rest() {
        let st = state().await;
        let db = &st.db;
        let broken = save(&st, None, input("Broken")).await.unwrap();
        let fine = save(&st, None, input("Fine")).await.unwrap();
        make_due(db, broken).await;
        make_due(db, fine).await;
        sqlx::query("UPDATE recurring_tickets SET timezone = 'Mars/Base' WHERE id = ?").bind(broken).execute(db).await.unwrap();
        assert_eq!(open_due(&st).await.unwrap(), 1);
        assert!(row(db, broken).await.unwrap().last_error.is_some());
        assert!(row(db, fine).await.unwrap().last_error.is_none());
    }
}
