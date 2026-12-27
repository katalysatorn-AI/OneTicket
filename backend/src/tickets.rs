//! Tickets. There is one ticket type; work is broken down by cascading a
//! ticket into child tickets (`parent_id`), to any depth.

use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    images, notes, notify, AppState,
};

pub const PREFIX: &str = "TICK";
pub const STATUSES: &[&str] = &["open", "in_progress", "blocked", "resolved", "closed"];

/// 42 -> "TICK00042". At least five digits, and always at least one leading
/// zero: 12345 -> "TICK012345", 123456 -> "TICK0123456".
pub fn format_id(id: i64) -> String {
    format_prefixed(PREFIX, id)
}

/// Accepts "TICK00042", "tick42" or "42".
pub fn parse_id(s: &str) -> Option<i64> {
    parse_prefixed(PREFIX, s)
}

/// The ID format shared by tickets and CIs: `prefix` plus at least five
/// digits, always with at least one leading zero.
pub fn format_prefixed(prefix: &str, id: i64) -> String {
    let width = (id.to_string().len() + 1).max(5);
    format!("{prefix}{id:0width$}")
}

/// Parses an ID made by `format_prefixed`; the prefix is optional and any case.
pub fn parse_prefixed(prefix: &str, s: &str) -> Option<i64> {
    let s = s.trim();
    let digits = match s.get(..prefix.len()) {
        Some(p) if p.eq_ignore_ascii_case(prefix) => &s[prefix.len()..],
        _ => s,
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|n| *n > 0)
}

#[derive(sqlx::FromRow)]
struct TicketRow {
    id: i64,
    parent_id: Option<i64>,
    title: String,
    description: String,
    status: String,
    impact: String,
    degradation: String,
    priority: i64,
    created_by: Option<String>,
    updated_by: Option<String>,
    respond_by: Option<String>,
    responded_at: Option<String>,
    due_at: Option<String>,
    due_by_hand: bool,
    sla: Option<String>,
    response_sla: Option<String>,
    assignee: Option<String>,
    assignee_id: Option<i64>,
    assignment_group_id: Option<i64>,
    assignment_group: Option<String>,
    resolve_children: bool,
    resolve_when_children_done: bool,
    created_at: String,
    updated_at: String,
    resolved_at: Option<String>,
    closed_at: Option<String>,
    closes_at: Option<String>,
    child_count: i64,
}

/// An affected user / caller, as shown on a ticket.
#[derive(Serialize, Clone, sqlx::FromRow)]
pub struct TicketContact {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
}

#[derive(Serialize)]
pub struct Ticket {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub description: String,
    pub status: String,
    /// Users affected: one, team, site, everyone.
    pub impact: String,
    /// How badly: minor, degraded, partial, down.
    pub degradation: String,
    /// 1 (P1, highest) to 4 (P4).
    pub priority: i64,
    /// None if the creator's account was deleted.
    pub created_by: Option<String>,
    pub assignee: Option<String>,
    pub assignee_id: Option<i64>,
    /// The team the ticket is assigned to; the assignee, if any, is a member.
    pub assignment_group_id: Option<i64>,
    pub assignment_group: Option<String>,
    /// The affected users / callers, in the order they were added. Public
    /// notes are emailed to all of them.
    pub contacts: Vec<TicketContact>,
    /// The CIs the ticket is about, in the order they were added.
    pub cis: Vec<TicketCi>,
    /// Resolving this ticket also resolves its open children.
    pub resolve_children: bool,
    /// This ticket is resolved once all its children are resolved or closed.
    pub resolve_when_children_done: bool,
    pub created_at: String,
    pub updated_at: String,
    /// Who last changed the ticket or added a note: a username, or what
    /// acted on its own (e.g. "Health check"), as in History.
    pub updated_by: Option<String>,
    /// SLA (sla.rs): respond by this time (from the priority's target),
    /// and when the first response (note, or move out of open) came.
    pub respond_by: Option<String>,
    pub responded_at: Option<String>,
    /// When it should be resolved: the priority's target, or set by hand.
    pub due_at: Option<String>,
    pub due_by_hand: bool,
    /// `on_track`, `due_soon`, `overdue`, or once done `met` / `missed`;
    /// null without a due date.
    pub sla: Option<String>,
    /// `pending`, `overdue`, `met` or `missed`; null without a target.
    pub response_sla: Option<String>,
    /// When it was last resolved (kept once closed).
    pub resolved_at: Option<String>,
    /// When it was closed; a closed ticket can't be changed.
    pub closed_at: Option<String>,
    /// For a resolved ticket: when it will close by itself.
    pub closes_at: Option<String>,
    pub child_count: i64,
}

impl From<TicketRow> for Ticket {
    fn from(r: TicketRow) -> Self {
        Ticket {
            id: format_id(r.id),
            parent_id: r.parent_id.map(format_id),
            title: r.title,
            description: r.description,
            status: r.status,
            impact: r.impact,
            degradation: r.degradation,
            priority: r.priority,
            created_by: r.created_by,
            assignee: r.assignee,
            assignee_id: r.assignee_id,
            assignment_group_id: r.assignment_group_id,
            assignment_group: r.assignment_group,
            contacts: Vec::new(), // filled in by `with_contacts`
            cis: Vec::new(),      // and so are these
            resolve_children: r.resolve_children,
            resolve_when_children_done: r.resolve_when_children_done,
            created_at: r.created_at,
            updated_at: r.updated_at,
            updated_by: r.updated_by,
            respond_by: r.respond_by,
            responded_at: r.responded_at,
            due_at: r.due_at,
            due_by_hand: r.due_by_hand,
            sla: r.sla,
            response_sla: r.response_sla,
            resolved_at: r.resolved_at,
            closed_at: r.closed_at,
            closes_at: r.closes_at,
            child_count: r.child_count,
        }
    }
}

const SELECT: &str = concat!(
    "
    SELECT t.id, t.parent_id, t.title, t.description, t.status, t.impact, t.degradation, t.priority,
           CASE WHEN c.is_system THEN c.display_name ELSE c.username END AS created_by, a.username AS assignee, t.assignee_id,
           t.assignment_group_id, ag.name AS assignment_group,
           t.resolve_children, t.resolve_when_children_done,
           t.created_at, t.updated_at, t.resolved_at, t.closed_at,
           CASE WHEN ub.id IS NULL OR ub.is_system THEN COALESCE(t.updated_by_label, ub.display_name) ELSE ub.username END AS updated_by,
           t.respond_by, t.responded_at, t.due_at, t.due_by_hand,
           ",
    crate::sla::sla_state_sql!(),
    " AS sla, ",
    crate::sla::sla_response_state_sql!(),
    " AS response_sla,
           CASE WHEN t.status = 'resolved' THEN strftime('%Y-%m-%dT%H:%M:%SZ', t.resolved_at,
                '+' || (SELECT close_after_days FROM ticket_settings WHERE id = 1) || ' days') END AS closes_at,
           (SELECT COUNT(*) FROM tickets k WHERE k.parent_id = t.id) AS child_count
    FROM tickets t
    LEFT JOIN users c ON c.id = t.created_by
    LEFT JOIN users a ON a.id = t.assignee_id
    LEFT JOIN groups ag ON ag.id = t.assignment_group_id
    LEFT JOIN users ub ON ub.id = t.updated_by_id"
);

#[derive(Serialize)]
pub struct TicketCi {
    /// e.g. "CI00001".
    pub id: String,
    pub name: String,
    pub status: String,
}

/// Turns rows into tickets with their contacts and CIs (one query each for
/// all of them).
async fn with_contacts(db: &sqlx::SqlitePool, rows: Vec<TicketRow>) -> AppResult<Vec<Ticket>> {
    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let links: Vec<(i64, i64, String, Option<String>)> = sqlx::query_as(
        "SELECT tc.ticket_id, c.id, c.name, c.email FROM ticket_contacts tc JOIN contacts c ON c.id = tc.contact_id
         WHERE tc.ticket_id IN (SELECT value FROM json_each(?)) ORDER BY tc.ticket_id, tc.position, c.id",
    )
    .bind(serde_json::to_string(&ids).unwrap_or_default())
    .fetch_all(db)
    .await?;
    let mut by_ticket: std::collections::HashMap<i64, Vec<TicketContact>> = std::collections::HashMap::new();
    for (tid, id, name, email) in links {
        by_ticket.entry(tid).or_default().push(TicketContact { id, name, email });
    }
    let ci_links: Vec<(i64, i64, String, String)> = sqlx::query_as(
        "SELECT tc.ticket_id, c.id, c.name, c.status FROM ticket_cis tc JOIN cis c ON c.id = tc.ci_id
         WHERE tc.ticket_id IN (SELECT value FROM json_each(?)) ORDER BY tc.ticket_id, tc.position, c.id",
    )
    .bind(serde_json::to_string(&ids).unwrap_or_default())
    .fetch_all(db)
    .await?;
    let mut cis_by_ticket: std::collections::HashMap<i64, Vec<TicketCi>> = std::collections::HashMap::new();
    for (tid, id, name, status) in ci_links {
        cis_by_ticket.entry(tid).or_default().push(TicketCi { id: crate::cis::format_id(id), name, status });
    }
    Ok(rows
        .into_iter()
        .map(|r| {
            let contacts = by_ticket.remove(&r.id).unwrap_or_default();
            let cis = cis_by_ticket.remove(&r.id).unwrap_or_default();
            Ticket { contacts, cis, ..Ticket::from(r) }
        })
        .collect())
}

/// These tickets, in the order given (unknown ids are skipped).
pub async fn by_ids(db: &sqlx::SqlitePool, ids: &[i64]) -> AppResult<Vec<Ticket>> {
    let rows: Vec<TicketRow> =
        sqlx::query_as(&format!("{SELECT} JOIN json_each(?) j ON j.value = t.id ORDER BY j.key"))
            .bind(serde_json::to_string(ids).unwrap_or_default())
            .fetch_all(db)
            .await?;
    with_contacts(db, rows).await
}

async fn fetch(state: &AppState, id: i64) -> AppResult<Ticket> {
    let row: TicketRow = sqlx::query_as(&format!("{SELECT} WHERE t.id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(with_contacts(&state.db, vec![row]).await?.remove(0))
}

fn path_id(s: &str) -> AppResult<i64> {
    parse_id(s).ok_or(AppError::NotFound)
}

fn check_status(s: &str) -> AppResult<()> {
    if s == "closed" {
        return Err(AppError::BadRequest(
            "tickets can't be closed by hand: resolve it, and it closes by itself after the days set in Settings"
                .into(),
        ));
    }
    if STATUSES.contains(&s) {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!("status must be one of {}", STATUSES.join(", "))))
    }
}

/// Refuses any change to a closed ticket (409): closed tickets are
/// read-only, including their notes, images and links to other tickets.
pub async fn ensure_not_closed<'c, E>(db: E, id: i64) -> AppResult<()>
where
    E: sqlx::Executor<'c, Database = sqlx::Sqlite>,
{
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM tickets WHERE id = ?").bind(id).fetch_optional(db).await?;
    if status.as_deref() == Some("closed") {
        return Err(AppError::Conflict(format!("{} is closed and can't be changed", format_id(id))));
    }
    Ok(())
}

/// Paging and sorting, for every list of tickets (`GET /api/tickets`,
/// queues).
#[derive(Deserialize, Default)]
pub struct PageQuery {
    /// `id` (newest ticket first by default as `-id`), `updated`,
    /// `priority`, `status` or `title`; `-` in front sorts descending.
    pub sort: Option<String>,
    /// Tickets per page, 1 to `MAX_LIMIT` (default `DEFAULT_LIMIT`).
    #[serde(default, deserialize_with = "number")]
    pub limit: Option<i64>,
    /// How many tickets to skip.
    #[serde(default, deserialize_with = "number")]
    pub offset: Option<i64>,
}

/// A number from a query string. (Flattened into another struct, serde
/// hands query values over as strings, so plain `Option<i64>` fails.)
fn number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum N {
        Int(i64),
        Text(String),
    }
    match Option::<N>::deserialize(d)? {
        None => Ok(None),
        Some(N::Int(i)) => Ok(Some(i)),
        Some(N::Text(s)) if s.trim().is_empty() => Ok(None),
        Some(N::Text(s)) => s.trim().parse().map(Some).map_err(|_| serde::de::Error::custom("must be a whole number")),
    }
}

pub const DEFAULT_LIMIT: i64 = 50;
pub const MAX_LIMIT: i64 = 500;

/// One page of tickets.
#[derive(Serialize)]
pub struct Page {
    pub tickets: Vec<Ticket>,
    /// How many tickets match, on all pages.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
    pub sort: String,
    /// Problems with the `q` query, e.g. an unknown group.
    pub warnings: Vec<String>,
}

/// The ORDER BY for a `sort` value; ties go by ticket ID the same way.
fn order_by(sort: &str) -> AppResult<String> {
    let (key, dir) = match sort.strip_prefix('-') {
        Some(k) => (k, "DESC"),
        None => (sort, "ASC"),
    };
    let col = match key {
        "id" => "t.id",
        "updated" => "t.updated_at",
        "priority" => "t.priority",
        "status" => {
            "CASE t.status WHEN 'open' THEN 0 WHEN 'in_progress' THEN 1 WHEN 'blocked' THEN 2 \
             WHEN 'resolved' THEN 3 ELSE 4 END"
        }
        "title" => "t.title COLLATE NOCASE",
        // Tickets without a due date (or done) last, either way round.
        "due" => {
            return Ok(format!(
                "(t.due_at IS NULL OR t.status IN ('resolved', 'closed')), t.due_at {dir}, t.id {dir}"
            ))
        }
        _ => {
            return Err(AppError::BadRequest(
                "sort must be id, updated, priority, status, title or due, optionally with -".into(),
            ))
        }
    };
    Ok(format!("{col} {dir}, t.id {dir}"))
}

/// A value bound into the WHERE clause.
pub enum Arg {
    Int(i64),
    Text(String),
}

/// One page of the tickets matching `conds` (SQL on `tickets t`, with `?`
/// for `args`) and, if given, among `ids`.
pub async fn page(
    db: &sqlx::SqlitePool,
    ids: Option<&[i64]>,
    mut conds: Vec<String>,
    mut args: Vec<Arg>,
    pq: &PageQuery,
    default_sort: &str,
) -> AppResult<Page> {
    let limit = pq.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(AppError::BadRequest(format!("limit must be 1 to {MAX_LIMIT}")));
    }
    let offset = pq.offset.unwrap_or(0);
    if offset < 0 {
        return Err(AppError::BadRequest("offset can't be negative".into()));
    }
    let sort = pq.sort.as_deref().filter(|s| !s.is_empty()).unwrap_or(default_sort).to_string();
    let order = order_by(&sort)?;
    if let Some(ids) = ids {
        conds.push("t.id IN (SELECT value FROM json_each(?))".into());
        args.push(Arg::Text(serde_json::to_string(ids).unwrap_or_default()));
    }
    let wh = if conds.is_empty() { "1=1".to_string() } else { conds.join(" AND ") };
    let count_sql = format!("SELECT COUNT(*) FROM tickets t WHERE {wh}");
    let ids_sql = format!("SELECT t.id FROM tickets t WHERE {wh} ORDER BY {order} LIMIT ? OFFSET ?");
    let mut count = sqlx::query_scalar::<_, i64>(&count_sql);
    let mut page_ids = sqlx::query_scalar::<_, i64>(&ids_sql);
    for a in &args {
        match a {
            Arg::Int(v) => {
                count = count.bind(*v);
                page_ids = page_ids.bind(*v);
            }
            Arg::Text(v) => {
                count = count.bind(v.clone());
                page_ids = page_ids.bind(v.clone());
            }
        }
    }
    let total = count.fetch_one(db).await?;
    let ids = page_ids.bind(limit).bind(offset).fetch_all(db).await?;
    Ok(Page { tickets: by_ids(db, &ids).await?, total, limit, offset, sort, warnings: Vec::new() })
}

#[derive(Deserialize)]
pub struct ListQuery {
    /// One status, or several separated by commas.
    pub status: Option<String>,
    /// Priorities 1 to 4, separated by commas.
    pub priority: Option<String>,
    /// A ticket ID to list its children, or "none" for top-level tickets only.
    pub parent: Option<String>,
    /// Search syntax: filters such as `group:"Service Desk" assigned:me` and
    /// words, as in global search and queues.
    pub q: Option<String>,
    #[serde(flatten)]
    pub page: PageQuery,
}

/// GET /api/tickets: one page of tickets, filtered and sorted.
async fn list(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Page>> {
    let mut conds = Vec::new();
    let mut args = Vec::new();
    match q.parent.as_deref() {
        None | Some("") => {}
        Some("none") => conds.push("t.parent_id IS NULL".into()),
        Some(p) => {
            conds.push("t.parent_id = ?".into());
            args.push(Arg::Int(parse_id(p).ok_or_else(|| AppError::BadRequest("bad parent id".into()))?));
        }
    }
    let list = |v: &Option<String>| -> Vec<String> {
        v.as_deref().unwrap_or("").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
    };
    let statuses = list(&q.status);
    if !statuses.is_empty() {
        for s in &statuses {
            check_status(s)?;
        }
        conds.push("t.status IN (SELECT value FROM json_each(?))".into());
        args.push(Arg::Text(serde_json::to_string(&statuses).unwrap_or_default()));
    }
    let priorities = list(&q.priority)
        .iter()
        .map(|p| p.trim_start_matches(['p', 'P']).parse::<i64>().ok().filter(|p| (1..=4).contains(p)))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| AppError::BadRequest("priority must be 1 to 4, separated by commas".into()))?;
    if !priorities.is_empty() {
        conds.push("t.priority IN (SELECT value FROM json_each(?))".into());
        args.push(Arg::Text(serde_json::to_string(&priorities).unwrap_or_default()));
    }
    let text = q.q.as_deref().map(str::trim).unwrap_or("");
    let (ids, warnings) = if text.is_empty() {
        (None, Vec::new())
    } else {
        let (ids, w) = crate::search::ticket_queries(&state, &me, &[text]).await?.remove(0);
        (Some(ids), w)
    };
    let mut page = page(&state.db, ids.as_deref(), conds, args, &q.page, "-id").await?;
    page.warnings = warnings;
    Ok(Json(page))
}

#[derive(Serialize)]
pub struct TicketDetail {
    #[serde(flatten)]
    pub ticket: Ticket,
    /// Root-first chain of ancestors, so the UI can show a breadcrumb.
    pub ancestors: Vec<Ticket>,
    pub children: Vec<Ticket>,
}

async fn get_one(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<TicketDetail>> {
    let id = path_id(&id)?;
    let ticket = fetch(&state, id).await?;

    let children: Vec<TicketRow> =
        sqlx::query_as(&format!("{SELECT} WHERE t.parent_id = ? ORDER BY t.id")).bind(id).fetch_all(&state.db).await?;

    let ancestors: Vec<TicketRow> = sqlx::query_as(&format!(
        "WITH RECURSIVE chain(id, depth) AS (
             SELECT parent_id, 1 FROM tickets WHERE id = ? AND parent_id IS NOT NULL
             UNION ALL
             SELECT p.parent_id, chain.depth + 1 FROM tickets p JOIN chain ON p.id = chain.id
             WHERE p.parent_id IS NOT NULL AND chain.depth < 100
         )
         {SELECT} JOIN chain ON chain.id = t.id ORDER BY chain.depth DESC"
    ))
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(TicketDetail {
        ticket,
        ancestors: with_contacts(&state.db, ancestors).await?,
        children: with_contacts(&state.db, children).await?,
    }))
}

#[derive(Deserialize)]
pub struct CreateTicket {
    pub title: String,
    /// Users affected: one, team, site or everyone (default one).
    pub impact: Option<String>,
    /// How badly: minor, degraded, partial or down (default minor).
    pub degradation: Option<String>,
    /// 1 to 4 (P1 to P4). Left out, the priority matrix decides; in
    /// automatic mode only the matrix's own priority is accepted.
    pub priority: Option<i64>,
    #[serde(default)]
    pub description: String,
    /// Optional parent ticket ID (e.g. "TICK00001") to cascade from.
    pub parent_id: Option<String>,
    pub assignee_id: Option<i64>,
    /// An assignment group; the assignee, if given, must be a member. Left
    /// out (and no assignee), the ticket gets the default assignment group;
    /// `null` means no group.
    #[serde(default, deserialize_with = "double_option")]
    pub assignment_group_id: Option<Option<i64>>,
    /// The affected users / callers (contact ids), in order.
    #[serde(default)]
    pub contact_ids: Vec<i64>,
    /// The CIs the ticket is about ("CI00001"), in order.
    #[serde(default)]
    pub ci_ids: Vec<String>,
}

/// The default assignment group, as a SQL expression for INSERTs: the group
/// set in Settings > Tickets, if it is still an assignment group.
pub const DEFAULT_GROUP_SQL: &str =
    "(SELECT g.id FROM ticket_settings s JOIN groups g ON g.id = s.default_assignment_group_id
     WHERE s.id = 1 AND g.is_assignment = 1)";

/// The assignment group for a new ticket: the one asked for, or, when the
/// request leaves the group out and names no assignee, the default.
pub async fn group_for_new(
    db: &sqlx::SqlitePool,
    requested: Option<Option<i64>>,
    assignee: Option<i64>,
) -> AppResult<Option<i64>> {
    match requested {
        Some(group) => Ok(group),
        None if assignee.is_none() => {
            Ok(sqlx::query_scalar(&format!("SELECT {DEFAULT_GROUP_SQL}")).fetch_one(db).await?)
        }
        None => Ok(None),
    }
}

/// Checks an assignment group / assignee pair: the group must be an
/// assignment group, the assignee an active user, and a member of the group
/// when both are set. `keep_group` is the group the ticket already has: it
/// stays valid even if it has since stopped being an assignment group.
pub async fn check_assignment(
    db: &sqlx::SqlitePool,
    group: Option<i64>,
    assignee: Option<i64>,
    keep_group: Option<i64>,
) -> AppResult<()> {
    let group_name = match group {
        Some(g) => {
            let row: Option<(String, bool)> = sqlx::query_as("SELECT name, is_assignment FROM groups WHERE id = ?")
                .bind(g)
                .fetch_optional(db)
                .await?;
            match row {
                Some((name, is_assignment)) if is_assignment || Some(g) == keep_group => Some(name),
                Some((name, _)) => return Err(AppError::BadRequest(format!("{name} isn't an assignment group"))),
                None => return Err(AppError::BadRequest("unknown assignment group".into())),
            }
        }
        None => None,
    };
    if let Some(a) = assignee {
        let user: Option<(String, bool)> =
            sqlx::query_as("SELECT username, is_active FROM users WHERE id = ? AND is_system = 0")
                .bind(a)
                .fetch_optional(db)
                .await?;
        let Some((username, active)) = user else { return Err(AppError::BadRequest("unknown assignee".into())) };
        if !active {
            return Err(AppError::BadRequest(format!("{username} is disabled and can't be assigned tickets")));
        }
        if let (Some(g), Some(name)) = (group, group_name) {
            if !is_member(db, g, a).await? {
                return Err(AppError::BadRequest(format!("{username} isn't a member of {name}")));
            }
        }
    }
    Ok(())
}

async fn is_member(db: &sqlx::SqlitePool, group: i64, user: i64) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM group_members WHERE group_id = ? AND user_id = ?)")
        .bind(group)
        .bind(user)
        .fetch_one(db)
        .await
}

/// Tells whoever a new assignment concerns: the assignee if there is a new
/// one, otherwise the members of a newly set group. Emails go out in the
/// background (see `notify`), next to in-app notifications.
fn notify_assignment(
    state: &AppState,
    id: i64,
    me: &crate::users::User,
    (old_group, old_assignee): (Option<i64>, Option<i64>),
    (group, assignee): (Option<i64>, Option<i64>),
) {
    use crate::notifications::{self as n, Kind, Who};
    if let Some(a) = assignee.filter(|a| Some(*a) != old_assignee) {
        notify::assigned(state, id, a, me);
        n::notify(state, Who::User(a), id, Kind::Assigned, me, String::new());
    } else if let Some(g) = group.filter(|g| Some(*g) != old_group && assignee.is_none()) {
        notify::assigned_group(state, id, g, me);
        n::notify(state, Who::Group(g), id, Kind::AssignedGroup, me, String::new());
    }
}

/// Drops repeats (keeping the first) and rejects contact ids that don't
/// exist, with a clearer message than the foreign key error would give.
pub async fn check_contacts(state: &AppState, ids: &[i64]) -> AppResult<Vec<i64>> {
    let mut out: Vec<i64> = Vec::new();
    for &id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    let found: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contacts WHERE id IN (SELECT value FROM json_each(?))")
        .bind(serde_json::to_string(&out).unwrap_or_default())
        .fetch_one(&state.db)
        .await?;
    if found as usize != out.len() {
        return Err(AppError::BadRequest("unknown contact".into()));
    }
    Ok(out)
}

/// Parses CI IDs, drops repeats (keeping the first) and checks each CI
/// exists and isn't retired. A retired CI already on the ticket (`keep`)
/// may stay: it was linked before it was retired.
pub async fn check_cis(db: &sqlx::SqlitePool, ids: &[String], keep: &[i64]) -> AppResult<Vec<i64>> {
    let mut out: Vec<i64> = Vec::new();
    for raw in ids {
        let id = crate::cis::parse_id(raw).ok_or_else(|| AppError::BadRequest(format!("{raw} isn't a Configuration Item ID")))?;
        if out.contains(&id) {
            continue;
        }
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM cis WHERE id = ?").bind(id).fetch_optional(db).await?;
        match status.as_deref() {
            None => return Err(AppError::BadRequest(format!("{} does not exist", crate::cis::format_id(id)))),
            Some("retired") if !keep.contains(&id) => {
                return Err(AppError::BadRequest(format!(
                    "{} is retired and can't be added to tickets",
                    crate::cis::format_id(id)
                )))
            }
            _ => out.push(id),
        }
    }
    Ok(out)
}

/// Replaces a ticket's CIs with `ids`, in that order.
async fn set_cis(tx: &mut sqlx::SqliteConnection, ticket_id: i64, ids: &[i64]) -> AppResult<()> {
    // Only what changed is removed or added (history records each), the
    // rest just get their new position.
    sqlx::query("DELETE FROM ticket_cis WHERE ticket_id = ? AND ci_id NOT IN (SELECT value FROM json_each(?))")
        .bind(ticket_id)
        .bind(serde_json::to_string(ids).unwrap_or_default())
        .execute(&mut *tx)
        .await?;
    for (position, id) in ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO ticket_cis (ticket_id, ci_id, position) VALUES (?, ?, ?)
             ON CONFLICT (ticket_id, ci_id) DO UPDATE SET position = excluded.position",
        )
        .bind(ticket_id)
        .bind(id)
        .bind(position as i64)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Replaces a ticket's contacts with `ids`, in that order.
async fn set_contacts(tx: &mut sqlx::SqliteConnection, ticket_id: i64, ids: &[i64]) -> AppResult<()> {
    // As for CIs: only changes are removed or added.
    sqlx::query(
        "DELETE FROM ticket_contacts WHERE ticket_id = ? AND contact_id NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(ticket_id)
    .bind(serde_json::to_string(ids).unwrap_or_default())
    .execute(&mut *tx)
    .await?;
    for (position, id) in ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO ticket_contacts (ticket_id, contact_id, position) VALUES (?, ?, ?)
             ON CONFLICT (ticket_id, contact_id) DO UPDATE SET position = excluded.position",
        )
        .bind(ticket_id)
        .bind(id)
        .bind(position as i64)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// A new ticket's impact, degradation and priority (see `priority::decide`).
async fn new_priority(
    db: &sqlx::SqlitePool,
    impact: Option<&str>,
    degradation: Option<&str>,
    asked: Option<i64>,
) -> AppResult<(String, String, i64)> {
    let impact = impact.unwrap_or("one");
    let degradation = degradation.unwrap_or("minor");
    crate::priority::check_impact(impact)?;
    crate::priority::check_degradation(degradation)?;
    let p = crate::priority::decide(db, impact, degradation, asked).await?;
    Ok((impact.to_string(), degradation.to_string(), p))
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CreateTicket>,
) -> AppResult<Json<Ticket>> {
    let id = create_ticket(&state, &me, req, Origin::Staff).await?;
    Ok(Json(fetch(&state, id).await?))
}

/// Where a new ticket comes from.
pub enum Origin {
    /// The staff app, its API or an email.
    Staff,
    /// The service portal: raised with that form, or the general request for
    /// `None`. The note becomes the ticket's first, internal note.
    Portal { form: Option<i64>, note: String },
    /// A recurring ticket (recurring.rs). `advance` is the date it was due
    /// and the next one; `None` when opened by hand.
    Recurring { id: i64, advance: Option<(String, Option<String>)> },
}

/// Opens a ticket as `me`. Returns its id.
pub async fn create_ticket(
    state: &AppState,
    me: &crate::users::User,
    req: CreateTicket,
    origin: Origin,
) -> AppResult<i64> {
    let title = req.title.trim();
    if title.is_empty() {
        return Err(AppError::BadRequest("title is required".into()));
    }
    let parent = match req.parent_id.as_deref().filter(|s| !s.is_empty()) {
        Some(p) => {
            let pid = parse_id(p).ok_or_else(|| AppError::BadRequest("bad parent id".into()))?;
            fetch(state, pid).await.map_err(|_| AppError::BadRequest(format!("{p} does not exist")))?;
            ensure_not_closed(&state.db, pid).await?;
            Some(pid)
        }
        None => None,
    };
    let contacts = check_contacts(state, &req.contact_ids).await?;
    let cis = check_cis(&state.db, &req.ci_ids, &[]).await?;
    let group = group_for_new(&state.db, req.assignment_group_id, req.assignee_id).await?;
    check_assignment(&state.db, group, req.assignee_id, None).await?;
    let (impact, degradation, priority) =
        new_priority(&state.db, req.impact.as_deref(), req.degradation.as_deref(), req.priority).await?;
    let mut tx = state.db.begin().await?;
    let actor = match &origin {
        Origin::Recurring { advance: Some(_), .. } => crate::audit::Actor::System("Recurring ticket"),
        _ => crate::audit::Actor::User(me.id),
    };
    crate::audit::set(&mut tx, actor).await?;
    let res = sqlx::query(
        "INSERT INTO tickets (parent_id, title, description, created_by, assignee_id, assignment_group_id,
                              impact, degradation, priority)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(parent)
    .bind(title)
    .bind(&req.description)
    .bind(me.id)
    .bind(req.assignee_id)
    .bind(group)
    .bind(&impact)
    .bind(&degradation)
    .bind(priority)
    .execute(&mut *tx)
    .await?;
    let id = res.last_insert_rowid();
    set_contacts(&mut tx, id, &contacts).await?;
    set_cis(&mut tx, id, &cis).await?;
    if let Origin::Portal { form, note } = &origin {
        sqlx::query("UPDATE tickets SET from_portal = 1, portal_form_id = ? WHERE id = ?")
            .bind(form)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if !note.trim().is_empty() {
            sqlx::query("INSERT INTO ticket_notes (ticket_id, author_id, body, is_public) VALUES (?, ?, ?, 0)")
                .bind(id)
                .bind(me.id)
                .bind(note.trim())
                .execute(&mut *tx)
                .await?;
        }
    }
    if let Origin::Recurring { id: recurring, advance } = &origin {
        sqlx::query(
            "UPDATE recurring_tickets SET last_ticket_id = ?, last_error = NULL,
               last_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
        )
        .bind(id)
        .bind(recurring)
        .execute(&mut *tx)
        .await?;
        if let Some((due, next)) = advance {
            // Changed or turned off in the meantime: this one is off.
            let moved = sqlx::query("UPDATE recurring_tickets SET next_at = ? WHERE id = ? AND next_at = ?")
                .bind(next)
                .bind(recurring)
                .bind(due)
                .execute(&mut *tx)
                .await?;
            if moved.rows_affected() == 0 {
                return Err(AppError::Conflict("the schedule was changed".into()));
            }
        }
    }
    let assignee = crate::groups::auto_assign(&mut tx, id).await?.or(req.assignee_id);
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    notify_assignment(state, id, me, (None, None), (group, assignee));
    Ok(id)
}

#[derive(Deserialize)]
pub struct NewParent {
    pub title: String,
    /// Users affected: one, team, site or everyone (default one).
    pub impact: Option<String>,
    /// How badly: minor, degraded, partial or down (default minor).
    pub degradation: Option<String>,
    /// 1 to 4 (P1 to P4). Left out, the priority matrix decides; in
    /// automatic mode only the matrix's own priority is accepted.
    pub priority: Option<i64>,
    #[serde(default)]
    pub description: String,
    pub assignee_id: Option<i64>,
    /// As for `CreateTicket`: left out, the default assignment group.
    #[serde(default, deserialize_with = "double_option")]
    pub assignment_group_id: Option<Option<i64>>,
    #[serde(default)]
    pub contact_ids: Vec<i64>,
    #[serde(default)]
    pub ci_ids: Vec<String>,
}

/// Creates a ticket and makes it this ticket's parent. A ticket has only one
/// parent, so if it already had one, the new ticket is inserted between them:
/// old parent -> new ticket -> this ticket.
async fn create_parent(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<NewParent>,
) -> AppResult<Json<Ticket>> {
    let id = path_id(&id)?;
    let title = req.title.trim();
    if title.is_empty() {
        return Err(AppError::BadRequest("title is required".into()));
    }
    let contacts = check_contacts(&state, &req.contact_ids).await?;
    let cis = check_cis(&state.db, &req.ci_ids, &[]).await?;
    let group = group_for_new(&state.db, req.assignment_group_id, req.assignee_id).await?;
    check_assignment(&state.db, group, req.assignee_id, None).await?;

    let (impact, degradation, priority) =
        new_priority(&state.db, req.impact.as_deref(), req.degradation.as_deref(), req.priority).await?;
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    let old_parent: Option<i64> = sqlx::query_scalar::<_, Option<i64>>("SELECT parent_id FROM tickets WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound)?;
    // The ticket gets a new parent, and its old parent a new child: neither
    // may be closed.
    ensure_not_closed(&mut *tx, id).await?;
    if let Some(p) = old_parent {
        ensure_not_closed(&mut *tx, p).await?;
    }
    let new_id = sqlx::query(
        "INSERT INTO tickets (parent_id, title, description, created_by, assignee_id, assignment_group_id,
                              impact, degradation, priority)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(old_parent)
    .bind(title)
    .bind(&req.description)
    .bind(me.id)
    .bind(req.assignee_id)
    .bind(group)
    .bind(&impact)
    .bind(&degradation)
    .bind(priority)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    set_contacts(&mut tx, new_id, &contacts).await?;
    set_cis(&mut tx, new_id, &cis).await?;
    sqlx::query("UPDATE tickets SET parent_id = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
        .bind(new_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let assignee = crate::groups::auto_assign(&mut tx, new_id).await?.or(req.assignee_id);
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    notify_assignment(&state, new_id, &me, (None, None), (group, assignee));
    Ok(Json(fetch(&state, new_id).await?))
}

#[derive(Deserialize)]
pub struct UpdateTicket {
    pub title: Option<String>,
    /// Changing either sets the priority from the matrix, unless `priority`
    /// is given too (suggested mode). Send `priority` only to change it.
    pub impact: Option<String>,
    pub degradation: Option<String>,
    pub priority: Option<i64>,
    pub description: Option<String>,
    pub status: Option<String>,
    /// `Some(None)` (JSON null) unassigns.
    #[serde(default, deserialize_with = "double_option")]
    pub assignee_id: Option<Option<i64>>,
    /// `Some(None)` (JSON null) removes the assignment group. Changing the
    /// group unassigns an assignee who isn't a member of the new one, unless
    /// the same request sets the assignee.
    #[serde(default, deserialize_with = "double_option")]
    pub assignment_group_id: Option<Option<i64>>,
    /// Replaces the contacts (affected users / callers), in order; `[]`
    /// removes them all.
    pub contact_ids: Option<Vec<i64>>,
    /// Replaces the CIs ("CI00001"), in order; `[]` removes them all.
    pub ci_ids: Option<Vec<String>>,
    pub resolve_children: Option<bool>,
    pub resolve_when_children_done: Option<bool>,
    /// A due date set by hand (RFC 3339); `null` goes back to the one from
    /// the priority's SLA target.
    #[serde(default, deserialize_with = "double_option")]
    pub due_at: Option<Option<String>>,
}

/// Distinguishes "field absent" (None) from "field: null" (Some(None)).
pub(crate) fn double_option<'de, D, T>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(de).map(Some)
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateTicket>,
) -> AppResult<Json<Ticket>> {
    let id = path_id(&id)?;
    let current = fetch(&state, id).await?;
    ensure_not_closed(&state.db, id).await?;

    let title = req.title.as_deref().map(str::trim).unwrap_or(&current.title).to_string();
    if title.is_empty() {
        return Err(AppError::BadRequest("title cannot be empty".into()));
    }
    let description = req.description.unwrap_or(current.description);
    let status = req.status.unwrap_or_else(|| current.status.clone());
    if status != current.status {
        check_status(&status)?;
    }
    let group = match req.assignment_group_id {
        Some(g) => g,
        None => current.assignment_group_id,
    };
    let mut assignee = match req.assignee_id {
        Some(a) => a,
        None => current.assignee_id,
    };
    // A new group drops an assignee from outside it, rather than refusing.
    if req.assignee_id.is_none() && group != current.assignment_group_id {
        if let (Some(g), Some(a)) = (group, assignee) {
            if !is_member(&state.db, g, a).await? {
                assignee = None;
            }
        }
    }
    // Only check what this request changes: an existing assignee who has
    // since left the group or been disabled doesn't block other edits.
    if group != current.assignment_group_id || assignee != current.assignee_id {
        let keep = current.assignment_group_id;
        let check_assignee = assignee.filter(|a| Some(*a) != current.assignee_id || group != keep);
        check_assignment(&state.db, group, check_assignee, keep).await?;
    }
    let contacts = match &req.contact_ids {
        Some(ids) => Some(check_contacts(&state, ids).await?),
        None => None,
    };
    let cis = match &req.ci_ids {
        Some(ids) => {
            let linked: Vec<i64> = sqlx::query_scalar("SELECT ci_id FROM ticket_cis WHERE ticket_id = ?")
                .bind(id)
                .fetch_all(&state.db)
                .await?;
            Some(check_cis(&state.db, ids, &linked).await?)
        }
        None => None,
    };

    let resolve_children = req.resolve_children.unwrap_or(current.resolve_children);
    let resolve_when_done = req.resolve_when_children_done.unwrap_or(current.resolve_when_children_done);

    // A new impact or degradation brings the priority back to the matrix's,
    // unless this request also picks one.
    let impact = req.impact.unwrap_or_else(|| current.impact.clone());
    let degradation = req.degradation.unwrap_or_else(|| current.degradation.clone());
    let pair_changed = impact != current.impact || degradation != current.degradation;
    if pair_changed {
        crate::priority::check_impact(&impact)?;
        crate::priority::check_degradation(&degradation)?;
    }
    let priority = match req.priority {
        Some(p) if p != current.priority || pair_changed => {
            crate::priority::decide(&state.db, &impact, &degradation, Some(p)).await?
        }
        _ if pair_changed => crate::priority::decide(&state.db, &impact, &degradation, None).await?,
        _ => current.priority,
    };

    // What the resolve rules need to look at after this change.
    let mut work = Vec::new();
    if status != current.status && is_done(&status) {
        work.push(Rule::Done(id));
    }
    if resolve_children && !current.resolve_children && status == "resolved" {
        work.push(Rule::ResolveChildren(id));
    }
    if resolve_when_done && !current.resolve_when_children_done {
        work.push(Rule::CheckChildren(id));
    }

    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    sqlx::query(
        "UPDATE tickets SET title = ?, description = ?, status = ?, assignee_id = ?, assignment_group_id = ?,
                resolve_children = ?, resolve_when_children_done = ?, impact = ?, degradation = ?, priority = ?,
                updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?",
    )
    .bind(title)
    .bind(description)
    .bind(&status)
    .bind(assignee)
    .bind(group)
    .bind(resolve_children)
    .bind(resolve_when_done)
    .bind(&impact)
    .bind(&degradation)
    .bind(priority)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if let Some(ids) = &contacts {
        set_contacts(&mut tx, id, ids).await?;
    }
    if let Some(ids) = &cis {
        set_cis(&mut tx, id, ids).await?;
    }
    match &req.due_at {
        None => {}
        Some(Some(due)) => {
            sqlx::query("UPDATE tickets SET due_by_hand = 1, due_at = ? WHERE id = ?")
                .bind(crate::sla::parse_due(due)?)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        Some(None) => {
            sqlx::query(&format!(
                "UPDATE tickets AS t SET due_by_hand = 0, due_at = {} WHERE t.id = ?",
                crate::sla::TARGET_DUE_SQL
            ))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }
    apply_resolve_rules(&mut tx, work).await?;
    // A new group with no assignee: the group may pick one. (Not when the
    // request itself unassigns: someone chose "no assignee".)
    if group != current.assignment_group_id && assignee.is_none() && req.assignee_id.is_none() {
        if let Some(picked) = crate::groups::auto_assign(&mut tx, id).await? {
            assignee = Some(picked);
        }
    }
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    // Tell a new assignee, or a newly set group (not on unassigning, or a
    // re-save that changes nothing).
    notify_assignment(&state, id, &me, (current.assignment_group_id, current.assignee_id), (group, assignee));
    if status != current.status {
        use crate::notifications::{notify, Kind, Who};
        notify(&state, Who::Followers, id, Kind::Status, &me, status);
    }
    Ok(Json(fetch(&state, id).await?))
}

/// Resolves a ticket from outside a request (e.g. a health check that
/// recovered), applying the resolve rules just as a user resolving it would.
/// Returns false, changing nothing, if it was already resolved or closed.
/// What a health check (URL monitor or webhook) does with the ticket it
/// opened last time, when its service goes down again.
#[derive(Debug, PartialEq, Eq)]
pub enum Outage {
    /// The ticket is still being worked on (open, in progress or blocked):
    /// keep using it.
    Active(i64),
    /// The ticket was resolved: it has been reopened.
    Reopened(i64),
    /// There is no ticket, or it was closed (or deleted): open a new one.
    New,
}

/// Decides, and reopens a resolved ticket. Resolved means "fixed, unless it
/// comes back", so an outage reopens it; closed is final, so an outage gets
/// a new ticket.
pub async fn outage_ticket(tx: &mut sqlx::SqliteConnection, last: Option<i64>) -> AppResult<Outage> {
    let Some(id) = last else { return Ok(Outage::New) };
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM tickets WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?;
    Ok(match status.as_deref() {
        None | Some("closed") => Outage::New,
        Some("resolved") => {
            sqlx::query(
                "UPDATE tickets SET status = 'open', updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            Outage::Reopened(id)
        }
        Some(_) => Outage::Active(id),
    })
}

pub async fn resolve(tx: &mut sqlx::SqliteConnection, id: i64) -> AppResult<bool> {
    let r = sqlx::query(
        "UPDATE tickets SET status = 'resolved', updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ? AND status NOT IN ('resolved', 'closed')",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        return Ok(false);
    }
    apply_resolve_rules(tx, vec![Rule::Done(id)]).await?;
    Ok(true)
}

fn is_done(status: &str) -> bool {
    status == "resolved" || status == "closed"
}

/// A step for `apply_resolve_rules`.
enum Rule {
    /// This ticket just became resolved or closed: resolve its children if
    /// it asks for that, and check whether its parent can now be resolved.
    Done(i64),
    /// Resolve this ticket's open children (and onwards down the tree).
    ResolveChildren(i64),
    /// Resolve this ticket if it asks for it and all its children are done.
    CheckChildren(i64),
}

/// Applies the resolve rules, following the knock-on effects up and down the
/// tree: resolving a child can resolve its parent, which can resolve the
/// grandparent, and resolving a parent can resolve its children's children.
/// Tickets that are already resolved or closed are never changed.
async fn apply_resolve_rules(tx: &mut sqlx::SqliteConnection, work: Vec<Rule>) -> AppResult<()> {
    if work.is_empty() {
        return Ok(());
    }
    // History shows these changes as made by the resolve rules, on behalf of
    // whoever set them off.
    let label = crate::audit::push_label(tx, "Resolve rules").await?;
    let r = run_resolve_rules(tx, work).await;
    crate::audit::restore_label(tx, label).await?;
    r
}

async fn run_resolve_rules(tx: &mut sqlx::SqliteConnection, mut work: Vec<Rule>) -> AppResult<()> {
    const SET_RESOLVED: &str = "UPDATE tickets SET status = 'resolved',
        updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?";
    // Tickets form a tree, so this ends; the cap is a guard against bad data.
    let mut steps = 0;
    while let Some(rule) = work.pop() {
        steps += 1;
        if steps > 10_000 {
            tracing::warn!("resolve rules stopped after 10000 steps");
            break;
        }
        match rule {
            Rule::Done(id) => {
                let (status, resolve_children, parent): (String, bool, Option<i64>) =
                    sqlx::query_as("SELECT status, resolve_children, parent_id FROM tickets WHERE id = ?")
                        .bind(id)
                        .fetch_one(&mut *tx)
                        .await?;
                if status == "resolved" && resolve_children {
                    work.push(Rule::ResolveChildren(id));
                }
                if let Some(p) = parent {
                    work.push(Rule::CheckChildren(p));
                }
            }
            Rule::ResolveChildren(id) => {
                let open: Vec<i64> = sqlx::query_scalar(
                    "SELECT id FROM tickets WHERE parent_id = ? AND status NOT IN ('resolved', 'closed')",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
                for child in open {
                    sqlx::query(SET_RESOLVED).bind(child).execute(&mut *tx).await?;
                    // Only downwards: the parent is already resolved.
                    let resolve_theirs: bool = sqlx::query_scalar("SELECT resolve_children FROM tickets WHERE id = ?")
                        .bind(child)
                        .fetch_one(&mut *tx)
                        .await?;
                    if resolve_theirs {
                        work.push(Rule::ResolveChildren(child));
                    }
                }
            }
            Rule::CheckChildren(id) => {
                let (status, wants): (String, bool) =
                    sqlx::query_as("SELECT status, resolve_when_children_done FROM tickets WHERE id = ?")
                        .bind(id)
                        .fetch_one(&mut *tx)
                        .await?;
                if !wants || is_done(&status) {
                    continue;
                }
                let (children, open): (i64, i64) = sqlx::query_as(
                    "SELECT COUNT(*), COUNT(*) FILTER (WHERE status NOT IN ('resolved', 'closed'))
                     FROM tickets WHERE parent_id = ?",
                )
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
                if children > 0 && open == 0 {
                    sqlx::query(SET_RESOLVED).bind(id).execute(&mut *tx).await?;
                    work.push(Rule::Done(id));
                }
            }
        }
    }
    Ok(())
}

/// The most tickets one bulk edit changes.
pub const BULK_MAX: usize = 500;
/// What a bulk edit may change.
const BULK_FIELDS: [&str; 4] = ["status", "priority", "assignment_group_id", "assignee_id"];

#[derive(Deserialize)]
pub struct BulkEdit {
    pub ids: Vec<String>,
    /// The same fields as PATCH /api/tickets/{id}, limited to BULK_FIELDS.
    pub changes: serde_json::Map<String, serde_json::Value>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct BulkOutcome {
    pub id: String,
    /// Why this ticket wasn't changed; None when it was.
    pub error: Option<String>,
}

/// Checks a bulk edit before anything changes: known fields only, at least
/// one, ids that parse, not too many. Returns the ids, without repeats.
pub fn check_bulk(req: &BulkEdit) -> AppResult<Vec<i64>> {
    if req.changes.is_empty() {
        return Err(AppError::BadRequest("choose something to change".into()));
    }
    if let Some(k) = req.changes.keys().find(|k| !BULK_FIELDS.contains(&k.as_str())) {
        return Err(AppError::BadRequest(format!("{k} can't be changed in bulk; only {}", BULK_FIELDS.join(", "))));
    }
    if req.ids.is_empty() || req.ids.len() > BULK_MAX {
        return Err(AppError::BadRequest(format!("choose 1 to {BULK_MAX} tickets")));
    }
    let mut ids = Vec::with_capacity(req.ids.len());
    for s in &req.ids {
        let id = path_id(s)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// POST /api/tickets/bulk: the same change to many tickets. Each ticket is
/// changed on its own, exactly as PATCH would (same checks, history,
/// cascades and notifications), so one that can't change (closed, assignee
/// not in its group, ...) doesn't stop the others. Returns each outcome.
async fn bulk(State(state): State<AppState>, CurrentUser(me): CurrentUser, Json(req): Json<BulkEdit>) -> AppResult<Json<Vec<BulkOutcome>>> {
    let ids = check_bulk(&req)?;
    // UpdateTicket isn't Clone (its double options), so it's parsed again
    // for each ticket; the first parse reports bad values before any change.
    let parse = || -> AppResult<UpdateTicket> {
        serde_json::from_value(serde_json::Value::Object(req.changes.clone()))
            .map_err(|e| AppError::BadRequest(format!("invalid change: {e}")))
    };
    parse()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let change = parse()?;
        let res = update(State(state.clone()), CurrentUser(me.clone()), Path(format_id(id)), Json(change)).await;
        out.push(BulkOutcome {
            id: format_id(id),
            error: res.err().map(|e| match e {
                AppError::Internal(_) => "something went wrong".to_string(),
                AppError::NotFound => "not found".to_string(),
                e => e.to_string(),
            }),
        });
    }
    Ok(Json(out))
}

pub fn router() -> Router<AppState> {
    crate::watchers::routes(Router::new())
        .route("/bulk", post(bulk))
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).patch(update))
        .route("/{id}/parent", post(create_parent))
        .route("/{id}/notes", get(notes::list).post(notes::create))
        .route("/{id}/images", images::upload_route())
        .route("/{id}/attachments", crate::attachments::ticket_route())
        .route("/{id}/contact-access", crate::contact_access::ticket_route())
        .route("/{id}/history", get(crate::audit::history))
        .route("/{id}/satisfaction", crate::satisfaction::ticket_route())
        .route("/{id}/ci-task", get(crate::webhooks::get_ci_task).post(crate::webhooks::do_ci_task))
}

#[cfg(test)]
mod bulk_tests {
    use super::*;

    fn req(ids: &[&str], changes: serde_json::Value) -> BulkEdit {
        BulkEdit { ids: ids.iter().map(|s| s.to_string()).collect(), changes: changes.as_object().unwrap().clone() }
    }

    #[test]
    fn checks_bulk_edits() {
        assert_eq!(check_bulk(&req(&["TICK00001", "2", "TICK00001"], serde_json::json!({"status": "resolved"}))).unwrap(), vec![1, 2]);
        assert!(check_bulk(&req(&["1"], serde_json::json!({}))).is_err());
        assert!(check_bulk(&req(&["1"], serde_json::json!({"title": "x"}))).is_err());
        assert!(check_bulk(&req(&[], serde_json::json!({"status": "open"}))).is_err());
        assert!(check_bulk(&req(&["nope"], serde_json::json!({"status": "open"}))).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_ids() {
        assert_eq!(format_id(1), "TICK00001");
        assert_eq!(format_id(9999), "TICK09999");
        assert_eq!(format_id(12345), "TICK012345");
        assert_eq!(format_id(123456), "TICK0123456");
    }

    #[test]
    fn parses_ids() {
        assert_eq!(parse_id("TICK00042"), Some(42));
        assert_eq!(parse_id("tick42"), Some(42));
        assert_eq!(parse_id("TICK012345"), Some(12345));
        assert_eq!(parse_id("42"), Some(42));
        assert_eq!(parse_id("TICK"), None);
        assert_eq!(parse_id("TICK0"), None);
        assert_eq!(parse_id("TICKabc"), None);
    }
}

#[cfg(test)]
mod outage_tests {
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;

    #[tokio::test]
    async fn active_kept_resolved_reopened_closed_replaced() {
        let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let mut tx = db.begin().await.unwrap();
        let mut ids = Vec::new();
        for s in ["open", "in_progress", "blocked", "resolved", "closed"] {
            let q = sqlx::query("INSERT INTO tickets (title, status) VALUES ('x', ?)").bind(s);
            ids.push(q.execute(&mut *tx).await.unwrap().last_insert_rowid());
        }
        for &id in &ids[..3] {
            assert_eq!(outage_ticket(&mut tx, Some(id)).await.unwrap(), Outage::Active(id));
        }
        assert_eq!(outage_ticket(&mut tx, Some(ids[3])).await.unwrap(), Outage::Reopened(ids[3]));
        let status: String = sqlx::query_scalar("SELECT status FROM tickets WHERE id = ?")
            .bind(ids[3])
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(status, "open");
        assert_eq!(outage_ticket(&mut tx, Some(ids[4])).await.unwrap(), Outage::New);
        assert_eq!(outage_ticket(&mut tx, Some(9999)).await.unwrap(), Outage::New);
        assert_eq!(outage_ticket(&mut tx, None).await.unwrap(), Outage::New);
    }
}

#[cfg(test)]
mod assignment_tests {
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;

    async fn db() -> sqlx::SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    async fn user(db: &sqlx::SqlitePool, name: &str, active: bool) -> i64 {
        sqlx::query("INSERT INTO users (username, is_active) VALUES (?, ?)")
            .bind(name)
            .bind(active)
            .execute(db)
            .await
            .unwrap()
            .last_insert_rowid()
    }

    async fn group(db: &sqlx::SqlitePool, name: &str, assignment: bool, members: &[i64]) -> i64 {
        let g = sqlx::query("INSERT INTO groups (name, is_assignment) VALUES (?, ?)")
            .bind(name)
            .bind(assignment)
            .execute(db)
            .await
            .unwrap()
            .last_insert_rowid();
        for m in members {
            sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES (?, ?)")
                .bind(g)
                .bind(m)
                .execute(db)
                .await
                .unwrap();
        }
        g
    }

    fn msg(r: AppResult<()>) -> String {
        match r {
            Err(AppError::BadRequest(m)) => m,
            other => format!("{:?}", other.is_ok()),
        }
    }

    #[tokio::test]
    async fn assignee_must_be_a_member_of_the_group() {
        let db = db().await;
        let (ann, bob) = (user(&db, "ann", true).await, user(&db, "bob", true).await);
        let desk = group(&db, "Desk", true, &[ann]).await;
        assert!(check_assignment(&db, Some(desk), Some(ann), None).await.is_ok());
        assert!(check_assignment(&db, Some(desk), None, None).await.is_ok());
        assert_eq!(msg(check_assignment(&db, Some(desk), Some(bob), None).await), "bob isn't a member of Desk");
        // Without a group, anyone active can be assigned.
        assert!(check_assignment(&db, None, Some(bob), None).await.is_ok());
    }

    #[tokio::test]
    async fn only_assignment_groups_and_active_users() {
        let db = db().await;
        let ann = user(&db, "ann", true).await;
        let gone = user(&db, "gone", false).await;
        let plain = group(&db, "Plain", false, &[ann]).await;
        assert_eq!(msg(check_assignment(&db, Some(plain), None, None).await), "Plain isn't an assignment group");
        // A group the ticket already has stays valid after it stops being one.
        assert!(check_assignment(&db, Some(plain), None, Some(plain)).await.is_ok());
        assert_eq!(msg(check_assignment(&db, Some(999), None, None).await), "unknown assignment group");
        assert_eq!(
            msg(check_assignment(&db, None, Some(gone), None).await),
            "gone is disabled and can't be assigned tickets"
        );
        assert_eq!(msg(check_assignment(&db, None, Some(999), None).await), "unknown assignee");
    }
}

#[cfg(test)]
mod default_group_tests {
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;

    #[tokio::test]
    async fn default_group_only_when_left_out() {
        let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let g: i64 = sqlx::query("INSERT INTO groups (name, is_assignment) VALUES ('Service desk', 1)")
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        let other: i64 = sqlx::query("INSERT INTO groups (name, is_assignment) VALUES ('Network', 1)")
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();

        // No default set: nothing.
        assert_eq!(group_for_new(&db, None, None).await.unwrap(), None);

        sqlx::query("UPDATE ticket_settings SET default_assignment_group_id = ? WHERE id = 1")
            .bind(g)
            .execute(&db)
            .await
            .unwrap();
        // Left out: the default. Chosen: that group. Explicit null: none.
        assert_eq!(group_for_new(&db, None, None).await.unwrap(), Some(g));
        assert_eq!(group_for_new(&db, Some(Some(other)), None).await.unwrap(), Some(other));
        assert_eq!(group_for_new(&db, Some(None), None).await.unwrap(), None);
        // An assignee without a group doesn't get the default.
        assert_eq!(group_for_new(&db, None, Some(1)).await.unwrap(), None);

        // No longer an assignment group: ignored.
        sqlx::query("UPDATE groups SET is_assignment = 0 WHERE id = ?").bind(g).execute(&db).await.unwrap();
        assert_eq!(group_for_new(&db, None, None).await.unwrap(), None);

        // Deleting the group clears the setting.
        sqlx::query("DELETE FROM groups WHERE id = ?").bind(g).execute(&db).await.unwrap();
        let set: Option<i64> =
            sqlx::query_scalar("SELECT default_assignment_group_id FROM ticket_settings WHERE id = 1")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(set, None);
    }
}

#[cfg(test)]
mod ci_link_tests {
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;

    #[tokio::test]
    async fn retired_cis_only_stay_if_already_linked() {
        let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        for (name, status) in [("live", "active"), ("old", "retired")] {
            sqlx::query("INSERT INTO cis (name, status) VALUES (?, ?)")
                .bind(name)
                .bind(status)
                .execute(&db)
                .await
                .unwrap();
        }
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // IDs in any accepted form; repeats dropped.
        assert_eq!(check_cis(&db, &ids(&["CI00001", "ci1", "1"]), &[]).await.unwrap(), vec![1]);
        // A retired CI can't be added...
        assert!(check_cis(&db, &ids(&["CI00002"]), &[]).await.is_err());
        // ...but may stay on a ticket it was already linked to.
        assert_eq!(check_cis(&db, &ids(&["CI00001", "CI00002"]), &[2]).await.unwrap(), vec![1, 2]);
        assert!(check_cis(&db, &ids(&["CI00009"]), &[]).await.is_err());
        assert!(check_cis(&db, &ids(&["TICK00001"]), &[]).await.is_err());
    }
}

#[cfg(test)]
mod paging_tests {
    use super::*;

    async fn db() -> sqlx::SqlitePool {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        // 7 tickets: titles g..a, priorities cycling 1..4, every other one open.
        for (i, title) in ["g", "f", "e", "d", "c", "b", "a"].iter().enumerate() {
            sqlx::query("INSERT INTO tickets (title, priority, status) VALUES (?, ?, ?)")
                .bind(title)
                .bind(i as i64 % 4 + 1)
                .bind(if i % 2 == 0 { "open" } else { "resolved" })
                .execute(&db)
                .await
                .unwrap();
        }
        db
    }

    fn pq(sort: &str, limit: i64, offset: i64) -> PageQuery {
        PageQuery { sort: Some(sort.into()), limit: Some(limit), offset: Some(offset) }
    }

    fn ids(p: &Page) -> Vec<String> {
        p.tickets.iter().map(|t| t.id.clone()).collect()
    }

    #[tokio::test]
    async fn pages_sort_and_count() {
        let db = db().await;
        let p = page(&db, None, vec![], vec![], &pq("-id", 3, 0), "-id").await.unwrap();
        assert_eq!((p.total, ids(&p)), (7, vec!["TICK00007".into(), "TICK00006".into(), "TICK00005".into()]));
        let p = page(&db, None, vec![], vec![], &pq("-id", 3, 6), "-id").await.unwrap();
        assert_eq!(ids(&p), vec!["TICK00001".to_string()]);
        let p = page(&db, None, vec![], vec![], &pq("title", 2, 0), "-id").await.unwrap();
        assert_eq!(p.tickets.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        // Priority, ties by ID.
        let p = page(&db, None, vec![], vec![], &pq("priority", 7, 0), "-id").await.unwrap();
        assert_eq!(p.tickets.iter().map(|t| t.priority).collect::<Vec<_>>(), [1, 1, 2, 2, 3, 3, 4]);
        assert_eq!(ids(&p)[..2], ["TICK00001".to_string(), "TICK00005".to_string()]);
        // Past the end: an empty page, the total still right.
        let p = page(&db, None, vec![], vec![], &pq("id", 10, 50), "-id").await.unwrap();
        assert_eq!((p.total, p.tickets.len()), (7, 0));
    }

    #[tokio::test]
    async fn filters_by_conditions_and_ids() {
        let db = db().await;
        let p = page(&db, Some(&[1, 2, 3, 4]), vec!["t.status = ?".into()], vec![Arg::Text("open".into())], &PageQuery::default(), "id")
            .await
            .unwrap();
        assert_eq!((p.total, ids(&p)), (2, vec!["TICK00001".into(), "TICK00003".into()]));
        assert_eq!((p.limit, p.offset, p.sort.as_str()), (DEFAULT_LIMIT, 0, "id"));
    }

    #[tokio::test]
    async fn rejects_bad_paging() {
        let db = db().await;
        for q in [pq("id", 0, 0), pq("id", MAX_LIMIT + 1, 0), pq("id", 10, -1), pq("colour", 10, 0)] {
            assert!(page(&db, None, vec![], vec![], &q, "-id").await.is_err());
        }
    }

    #[test]
    fn page_query_from_a_query_string() {
        #[derive(Deserialize)]
        struct Q {
            status: Option<String>,
            #[serde(flatten)]
            page: PageQuery,
        }
        let parse = |qs: &str| Query::<Q>::try_from_uri(&format!("http://x/?{qs}").parse().unwrap()).map(|q| q.0);
        let q = parse("status=open&limit=25&offset=50&sort=-priority").unwrap();
        assert_eq!((q.status.as_deref(), q.page.limit, q.page.offset, q.page.sort.as_deref()), (Some("open"), Some(25), Some(50), Some("-priority")));
        let q = parse("limit=").unwrap();
        assert_eq!(q.page.limit, None);
        assert!(parse("limit=ten").is_err());
    }
}

#[cfg(test)]
mod updated_by_tests {
    use super::*;

    #[tokio::test]
    async fn follows_changes_notes_and_system_actors() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let mut ids = Vec::new();
        for name in ["ann", "bob", "cat"] {
            ids.push(
                sqlx::query("INSERT INTO users (username) VALUES (?)").bind(name).execute(&db).await.unwrap().last_insert_rowid(),
            );
        }
        let t = sqlx::query("INSERT INTO tickets (title, created_by) VALUES ('Printer', ?)")
            .bind(ids[0])
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        let by = || async { by_ids(&db, &[t]).await.unwrap().remove(0).updated_by };
        assert_eq!(by().await.as_deref(), Some("ann"));

        let mut conn = db.acquire().await.unwrap();
        crate::audit::set(&mut conn, crate::audit::Actor::User(ids[1])).await.unwrap();
        sqlx::query("UPDATE tickets SET status = 'in_progress' WHERE id = ?").bind(t).execute(&mut *conn).await.unwrap();
        crate::audit::clear(&mut conn).await.unwrap();
        drop(conn);
        assert_eq!(by().await.as_deref(), Some("bob"));

        sqlx::query("INSERT INTO ticket_notes (ticket_id, author_id, body) VALUES (?, ?, 'hi')")
            .bind(t)
            .bind(ids[2])
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(by().await.as_deref(), Some("cat"));

        let mut conn = db.acquire().await.unwrap();
        crate::audit::set(&mut conn, crate::audit::Actor::System("URL check \"Plex\"")).await.unwrap();
        sqlx::query("UPDATE tickets SET status = 'resolved' WHERE id = ?").bind(t).execute(&mut *conn).await.unwrap();
        crate::audit::clear(&mut conn).await.unwrap();
        drop(conn);
        assert_eq!(by().await.as_deref(), Some("URL check \"Plex\""));
    }
}
