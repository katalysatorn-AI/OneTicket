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
    let width = (id.to_string().len() + 1).max(5);
    format!("{PREFIX}{id:0width$}")
}

/// Accepts "TICK00042", "tick42" or "42".
pub fn parse_id(s: &str) -> Option<i64> {
    let s = s.trim();
    let digits = if s.len() >= PREFIX.len() && s[..PREFIX.len()].eq_ignore_ascii_case(PREFIX) {
        &s[PREFIX.len()..]
    } else {
        s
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
    created_by: Option<String>,
    assignee: Option<String>,
    assignee_id: Option<i64>,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    contact_email: Option<String>,
    resolve_children: bool,
    resolve_when_children_done: bool,
    created_at: String,
    updated_at: String,
    child_count: i64,
}

/// The affected user / caller, as shown on a ticket.
#[derive(Serialize)]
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
    /// None if the creator's account was deleted.
    pub created_by: Option<String>,
    pub assignee: Option<String>,
    pub assignee_id: Option<i64>,
    /// The affected user / caller, if one is set.
    pub contact: Option<TicketContact>,
    /// Resolving this ticket also resolves its open children.
    pub resolve_children: bool,
    /// This ticket is resolved once all its children are resolved or closed.
    pub resolve_when_children_done: bool,
    pub created_at: String,
    pub updated_at: String,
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
            created_by: r.created_by,
            assignee: r.assignee,
            assignee_id: r.assignee_id,
            contact: match (r.contact_id, r.contact_name) {
                (Some(id), Some(name)) => Some(TicketContact { id, name, email: r.contact_email }),
                _ => None,
            },
            resolve_children: r.resolve_children,
            resolve_when_children_done: r.resolve_when_children_done,
            created_at: r.created_at,
            updated_at: r.updated_at,
            child_count: r.child_count,
        }
    }
}

const SELECT: &str = "
    SELECT t.id, t.parent_id, t.title, t.description, t.status,
           c.username AS created_by, a.username AS assignee, t.assignee_id,
           t.contact_id, ct.name AS contact_name, ct.email AS contact_email,
           t.resolve_children, t.resolve_when_children_done,
           t.created_at, t.updated_at,
           (SELECT COUNT(*) FROM tickets k WHERE k.parent_id = t.id) AS child_count
    FROM tickets t
    LEFT JOIN users c ON c.id = t.created_by
    LEFT JOIN users a ON a.id = t.assignee_id
    LEFT JOIN contacts ct ON ct.id = t.contact_id";

async fn fetch(state: &AppState, id: i64) -> AppResult<Ticket> {
    let row: TicketRow = sqlx::query_as(&format!("{SELECT} WHERE t.id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(row.into())
}

fn path_id(s: &str) -> AppResult<i64> {
    parse_id(s).ok_or(AppError::NotFound)
}

fn check_status(s: &str) -> AppResult<()> {
    if STATUSES.contains(&s) {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!("status must be one of {}", STATUSES.join(", "))))
    }
}

#[derive(Deserialize)]
pub struct ListQuery {
    pub status: Option<String>,
    /// A ticket ID to list its children, or "none" for top-level tickets only.
    pub parent: Option<String>,
}

async fn list(
    State(state): State<AppState>,
    _u: CurrentUser,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<Ticket>>> {
    let mut sql = format!("{SELECT} WHERE 1=1");
    let mut parent_id = None;
    match q.parent.as_deref() {
        None | Some("") => {}
        Some("none") => sql.push_str(" AND t.parent_id IS NULL"),
        Some(p) => {
            parent_id = Some(parse_id(p).ok_or_else(|| AppError::BadRequest("bad parent id".into()))?);
            sql.push_str(" AND t.parent_id = ?");
        }
    }
    if let Some(s) = q.status.as_deref().filter(|s| !s.is_empty()) {
        check_status(s)?;
        sql.push_str(" AND t.status = ?");
    }
    sql.push_str(" ORDER BY t.id DESC");

    let mut query = sqlx::query_as::<_, TicketRow>(&sql);
    if let Some(p) = parent_id {
        query = query.bind(p);
    }
    if let Some(s) = q.status.as_deref().filter(|s| !s.is_empty()) {
        query = query.bind(s);
    }
    let rows = query.fetch_all(&state.db).await?;
    Ok(Json(rows.into_iter().map(Ticket::from).collect()))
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

    let children: Vec<TicketRow> = sqlx::query_as(&format!("{SELECT} WHERE t.parent_id = ? ORDER BY t.id"))
        .bind(id)
        .fetch_all(&state.db)
        .await?;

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
        ancestors: ancestors.into_iter().map(Ticket::from).collect(),
        children: children.into_iter().map(Ticket::from).collect(),
    }))
}

#[derive(Deserialize)]
pub struct CreateTicket {
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// Optional parent ticket ID (e.g. "TICK00001") to cascade from.
    pub parent_id: Option<String>,
    pub assignee_id: Option<i64>,
    /// The affected user / caller (a contact id).
    pub contact_id: Option<i64>,
}

/// Rejects a contact id that doesn't exist, with a clearer message than the
/// foreign key error would give.
async fn check_contact(state: &AppState, contact_id: Option<i64>) -> AppResult<()> {
    if let Some(cid) = contact_id {
        let found: Option<i64> = sqlx::query_scalar("SELECT id FROM contacts WHERE id = ?")
            .bind(cid)
            .fetch_optional(&state.db)
            .await?;
        if found.is_none() {
            return Err(AppError::BadRequest("unknown contact".into()));
        }
    }
    Ok(())
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CreateTicket>,
) -> AppResult<Json<Ticket>> {
    let title = req.title.trim();
    if title.is_empty() {
        return Err(AppError::BadRequest("title is required".into()));
    }
    let parent = match req.parent_id.as_deref().filter(|s| !s.is_empty()) {
        Some(p) => {
            let pid = parse_id(p).ok_or_else(|| AppError::BadRequest("bad parent id".into()))?;
            fetch(&state, pid).await.map_err(|_| AppError::BadRequest(format!("{p} does not exist")))?;
            Some(pid)
        }
        None => None,
    };
    check_contact(&state, req.contact_id).await?;
    let res = sqlx::query(
        "INSERT INTO tickets (parent_id, title, description, created_by, assignee_id, contact_id)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(parent)
    .bind(title)
    .bind(&req.description)
    .bind(me.id)
    .bind(req.assignee_id)
    .bind(req.contact_id)
    .execute(&state.db)
    .await?;
    let id = res.last_insert_rowid();
    if let Some(a) = req.assignee_id {
        notify::assigned(&state, id, a, &me);
    }
    Ok(Json(fetch(&state, id).await?))
}

#[derive(Deserialize)]
pub struct NewParent {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub assignee_id: Option<i64>,
    pub contact_id: Option<i64>,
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
    check_contact(&state, req.contact_id).await?;

    let mut tx = state.db.begin().await?;
    let old_parent: Option<i64> = sqlx::query_scalar::<_, Option<i64>>("SELECT parent_id FROM tickets WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound)?;
    let new_id = sqlx::query(
        "INSERT INTO tickets (parent_id, title, description, created_by, assignee_id, contact_id)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(old_parent)
    .bind(title)
    .bind(&req.description)
    .bind(me.id)
    .bind(req.assignee_id)
    .bind(req.contact_id)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    sqlx::query(
        "UPDATE tickets SET parent_id = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
    )
    .bind(new_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if let Some(a) = req.assignee_id {
        notify::assigned(&state, new_id, a, &me);
    }
    Ok(Json(fetch(&state, new_id).await?))
}

#[derive(Deserialize)]
pub struct UpdateTicket {
    pub title: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    /// `Some(None)` (JSON null) unassigns.
    #[serde(default, deserialize_with = "double_option")]
    pub assignee_id: Option<Option<i64>>,
    /// `Some(None)` (JSON null) clears the affected user / caller.
    #[serde(default, deserialize_with = "double_option")]
    pub contact_id: Option<Option<i64>>,
    pub resolve_children: Option<bool>,
    pub resolve_when_children_done: Option<bool>,
}

/// Distinguishes "field absent" (None) from "field: null" (Some(None)).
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
    Path(id): Path<String>,
    Json(req): Json<UpdateTicket>,
) -> AppResult<Json<Ticket>> {
    let id = path_id(&id)?;
    let current = fetch(&state, id).await?;

    let title = req.title.as_deref().map(str::trim).unwrap_or(&current.title).to_string();
    if title.is_empty() {
        return Err(AppError::BadRequest("title cannot be empty".into()));
    }
    let description = req.description.unwrap_or(current.description);
    let status = req.status.unwrap_or_else(|| current.status.clone());
    check_status(&status)?;
    let assignee = match req.assignee_id {
        Some(a) => a,
        None => current.assignee_id,
    };
    let contact = match req.contact_id {
        Some(c) => {
            check_contact(&state, c).await?;
            c
        }
        None => current.contact.map(|c| c.id),
    };

    let resolve_children = req.resolve_children.unwrap_or(current.resolve_children);
    let resolve_when_done = req.resolve_when_children_done.unwrap_or(current.resolve_when_children_done);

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
    sqlx::query(
        "UPDATE tickets SET title = ?, description = ?, status = ?, assignee_id = ?, contact_id = ?,
                resolve_children = ?, resolve_when_children_done = ?,
                updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?",
    )
    .bind(title)
    .bind(description)
    .bind(&status)
    .bind(assignee)
    .bind(contact)
    .bind(resolve_children)
    .bind(resolve_when_done)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    apply_resolve_rules(&mut tx, work).await?;
    tx.commit().await?;
    // Tell a new assignee (not someone unassigned, or re-saved unchanged).
    if let Some(a) = assignee.filter(|a| Some(*a) != current.assignee_id) {
        notify::assigned(&state, id, a, &me);
    }
    Ok(Json(fetch(&state, id).await?))
}

/// Resolves a ticket from outside a request (e.g. a health check that
/// recovered), applying the resolve rules just as a user resolving it would.
/// Returns false, changing nothing, if it was already resolved or closed.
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
async fn apply_resolve_rules(tx: &mut sqlx::SqliteConnection, mut work: Vec<Rule>) -> AppResult<()> {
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

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).patch(update))
        .route("/{id}/parent", post(create_parent))
        .route("/{id}/notes", get(notes::list).post(notes::create))
        .route("/{id}/images", images::upload_route())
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
