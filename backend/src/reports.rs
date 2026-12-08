//! Reports: open tickets by group and priority, time to resolve, tickets and
//! outages per CI, and a CSV export of tickets. Read-only and computed on
//! request, so there's nothing to keep in step. Any signed-in staff user can
//! see them.
//!
//! A period is `from` and `to` (dates, both included, UTC); the default is
//! the last 30 days. "Open by group" is always as of now.

use axum::{
    extract::{Query, State},
    http::header,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use chrono::{Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    AppState,
};

#[derive(Deserialize)]
pub struct Period {
    pub from: Option<String>,
    pub to: Option<String>,
}

/// The period as `[start, end)` timestamps, as stored (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn bounds(p: &Period, today: NaiveDate) -> AppResult<(NaiveDate, NaiveDate, String, String)> {
    let parse = |v: &Option<String>, default: NaiveDate| -> AppResult<NaiveDate> {
        match v.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(default),
            Some(s) => NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| AppError::BadRequest(format!("{s} isn't a date (YYYY-MM-DD)"))),
        }
    };
    let to = parse(&p.to, today)?;
    let from = parse(&p.from, to - Duration::days(29))?;
    if from > to {
        return Err(AppError::BadRequest("from must not be after to".into()));
    }
    if (to - from).num_days() > 3660 {
        return Err(AppError::BadRequest("the period can be at most ten years".into()));
    }
    let start = format!("{from}T00:00:00Z");
    let end = format!("{}T00:00:00Z", to + Duration::days(1));
    Ok((from, to, start, end))
}

#[derive(Serialize, Default, Clone, PartialEq, Debug)]
pub struct GroupRow {
    pub group: Option<String>,
    /// Open tickets by priority: index 0 is P1.
    pub by_priority: [i64; 4],
    pub total: i64,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct ResolveRow {
    pub priority: i64,
    pub resolved: i64,
    pub mean_hours: Option<f64>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct CiRow {
    #[serde(serialize_with = "ci_id")]
    pub id: i64,
    pub name: String,
    pub tickets: i64,
    pub outages: i64,
}

fn ci_id<S: serde::Serializer>(id: &i64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&crate::cis::format_id(*id))
}

#[derive(Serialize)]
pub struct Report {
    pub from: String,
    pub to: String,
    pub open_by_group: Vec<GroupRow>,
    pub opened: i64,
    pub resolved: i64,
    pub mean_hours: Option<f64>,
    pub median_hours: Option<f64>,
    pub by_priority: Vec<ResolveRow>,
    pub cis: Vec<CiRow>,
    /// Satisfaction surveys sent and answered in the period.
    pub satisfaction: crate::satisfaction::Stats,
}

/// Rows of (group, priority, count) into one row per group, biggest first,
/// "no group" last.
pub fn pivot(rows: Vec<(Option<String>, i64, i64)>) -> Vec<GroupRow> {
    let mut out: Vec<GroupRow> = Vec::new();
    for (group, priority, n) in rows {
        let i = match out.iter().position(|r| r.group == group) {
            Some(i) => i,
            None => {
                out.push(GroupRow { group: group.clone(), ..Default::default() });
                out.len() - 1
            }
        };
        if (1..=4).contains(&priority) {
            out[i].by_priority[(priority - 1) as usize] += n;
        }
        out[i].total += n;
    }
    out.sort_by(|a, b| a.group.is_none().cmp(&b.group.is_none()).then(b.total.cmp(&a.total)).then(a.group.cmp(&b.group)));
    out
}

pub fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let m = v.len() / 2;
    Some(if v.len() % 2 == 0 { (v[m - 1] + v[m]) / 2.0 } else { v[m] })
}

const HOURS: &str = "(julianday(t.resolved_at) - julianday(t.created_at)) * 24";

/// GET /api/reports?from=&to=
async fn report(State(state): State<AppState>, _u: CurrentUser, Query(p): Query<Period>) -> AppResult<Json<Report>> {
    let (from, to, start, end) = bounds(&p, Utc::now().date_naive())?;
    let db = &state.db;
    let open: Vec<(Option<String>, i64, i64)> = sqlx::query_as(
        "SELECT g.name, t.priority, COUNT(*) FROM tickets t LEFT JOIN groups g ON g.id = t.assignment_group_id
         WHERE t.status NOT IN ('resolved', 'closed') GROUP BY g.name, t.priority",
    )
    .fetch_all(db)
    .await?;
    let opened: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE created_at >= ? AND created_at < ?")
        .bind(&start)
        .bind(&end)
        .fetch_one(db)
        .await?;
    let hours: Vec<f64> = sqlx::query_scalar(&format!(
        "SELECT {HOURS} FROM tickets t WHERE t.resolved_at >= ? AND t.resolved_at < ?"
    ))
    .bind(&start)
    .bind(&end)
    .fetch_all(db)
    .await?;
    let by_priority: Vec<ResolveRow> = sqlx::query_as(&format!(
        "SELECT t.priority, COUNT(*) AS resolved, AVG({HOURS}) AS mean_hours FROM tickets t
         WHERE t.resolved_at >= ? AND t.resolved_at < ? GROUP BY t.priority ORDER BY t.priority"
    ))
    .bind(&start)
    .bind(&end)
    .fetch_all(db)
    .await?;
    let cis: Vec<CiRow> = sqlx::query_as(
        "SELECT c.id, c.name, COUNT(*) AS tickets, SUM(t.degradation = 'down') AS outages
         FROM ticket_cis tc JOIN tickets t ON t.id = tc.ticket_id JOIN cis c ON c.id = tc.ci_id
         WHERE t.created_at >= ? AND t.created_at < ?
         GROUP BY c.id ORDER BY outages DESC, tickets DESC, c.name COLLATE NOCASE LIMIT 25",
    )
    .bind(&start)
    .bind(&end)
    .fetch_all(db)
    .await?;
    let satisfaction = crate::satisfaction::stats(db, &start, &end).await?;
    let mean_hours = (!hours.is_empty()).then(|| hours.iter().sum::<f64>() / hours.len() as f64);
    Ok(Json(Report {
        from: from.to_string(),
        to: to.to_string(),
        open_by_group: pivot(open),
        opened,
        resolved: hours.len() as i64,
        mean_hours,
        median_hours: median(hours),
        by_priority,
        cis,
        satisfaction,
    }))
}

/// One CSV field: quoted when needed, and a leading = + - @ (which
/// spreadsheets run as a formula) made harmless with a '.
pub fn csv_field(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

#[derive(sqlx::FromRow)]
struct CsvRow {
    id: i64,
    title: String,
    status: String,
    priority: i64,
    impact: String,
    degradation: String,
    grp: Option<String>,
    assignee: Option<String>,
    created_by: Option<String>,
    created_at: String,
    resolved_at: Option<String>,
    closed_at: Option<String>,
    hours: Option<f64>,
}

/// GET /api/reports/tickets.csv?from=&to=: tickets opened in the period.
async fn csv(State(state): State<AppState>, _u: CurrentUser, Query(p): Query<Period>) -> AppResult<impl IntoResponse> {
    let (from, to, start, end) = bounds(&p, Utc::now().date_naive())?;
    let rows: Vec<CsvRow> = sqlx::query_as(&format!(
        "SELECT t.id, t.title, t.status, t.priority, t.impact, t.degradation, g.name AS grp,
                COALESCE(NULLIF(a.display_name, ''), a.username) AS assignee,
                COALESCE(NULLIF(c.display_name, ''), c.username) AS created_by,
                t.created_at, t.resolved_at, t.closed_at, {HOURS} AS hours
         FROM tickets t LEFT JOIN groups g ON g.id = t.assignment_group_id
         LEFT JOIN users a ON a.id = t.assignee_id LEFT JOIN users c ON c.id = t.created_by
         WHERE t.created_at >= ? AND t.created_at < ? ORDER BY t.id"
    ))
    .bind(&start)
    .bind(&end)
    .fetch_all(&state.db)
    .await?;
    let mut out = String::from(
        "ticket,title,status,priority,users_affected,degradation,assignment_group,assignee,opened_by,opened_at,resolved_at,closed_at,hours_to_resolve\r\n",
    );
    for r in rows {
        let fields = [
            crate::tickets::format_id(r.id),
            r.title,
            r.status,
            format!("P{}", r.priority),
            r.impact,
            r.degradation,
            r.grp.unwrap_or_default(),
            r.assignee.unwrap_or_default(),
            r.created_by.unwrap_or_default(),
            r.created_at,
            r.resolved_at.unwrap_or_default(),
            r.closed_at.unwrap_or_default(),
            r.hours.map(|h| format!("{h:.1}")).unwrap_or_default(),
        ];
        out.push_str(&fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"oneticket-tickets-{from}-to-{to}.csv\"")),
        ],
        out,
    ))
}

/// Mounted at /api/reports.
pub fn router() -> Router<AppState> {
    Router::new().route("/", get(report)).route("/tickets.csv", get(csv))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn periods() {
        let p = |f: Option<&str>, t: Option<&str>| Period { from: f.map(Into::into), to: t.map(Into::into) };
        let (from, to, start, end) = bounds(&p(None, None), d("2026-12-06")).unwrap();
        assert_eq!((from, to), (d("2026-11-07"), d("2026-12-06")));
        assert_eq!((start.as_str(), end.as_str()), ("2026-11-07T00:00:00Z", "2026-12-07T00:00:00Z"));
        assert!(bounds(&p(Some("2026-12-07"), Some("2026-12-06")), d("2026-12-06")).is_err());
        assert!(bounds(&p(Some("yesterday"), None), d("2026-12-06")).is_err());
    }

    #[test]
    fn pivots_and_medians() {
        let rows = pivot(vec![(None, 1, 2), (Some("Net".into()), 2, 3), (Some("Net".into()), 4, 1), (Some("Desk".into()), 1, 5)]);
        assert_eq!(rows.iter().map(|r| (r.group.clone(), r.total)).collect::<Vec<_>>(), vec![
            (Some("Desk".into()), 5),
            (Some("Net".into()), 4),
            (None, 2)
        ]);
        assert_eq!(rows[1].by_priority, [0, 3, 0, 1]);
        assert_eq!(median(vec![]), None);
        assert_eq!(median(vec![5.0, 1.0, 3.0]), Some(3.0));
        assert_eq!(median(vec![4.0, 1.0, 3.0, 2.0]), Some(2.5));
    }

    #[test]
    fn csv_is_safe() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_field("-5"), "'-5");
    }

    #[tokio::test]
    async fn queries_run() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let t = sqlx::query("INSERT INTO tickets (title, degradation) VALUES ('t', 'down')").execute(&db).await.unwrap().last_insert_rowid();
        let c = sqlx::query("INSERT INTO cis (name) VALUES ('VPN')").execute(&db).await.unwrap().last_insert_rowid();
        sqlx::query("INSERT INTO ticket_cis (ticket_id, ci_id, position) VALUES (?, ?, 0)").bind(t).bind(c).execute(&db).await.unwrap();
        let cis: Vec<CiRow> = sqlx::query_as(
            "SELECT c.id, c.name, COUNT(*) AS tickets, SUM(t.degradation = 'down') AS outages
             FROM ticket_cis tc JOIN tickets t ON t.id = tc.ticket_id JOIN cis c ON c.id = tc.ci_id GROUP BY c.id",
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!((cis[0].tickets, cis[0].outages), (1, 1));
    }
}
