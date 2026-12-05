//! Configuration items (CIs): the things tickets are about, such as servers,
//! services, applications and laptops. Contacts say *who* is affected; CIs
//! say *what*. There is one CI type, as there is one ticket type: what a CI
//! is comes from its kind, picked from a list admins manage. CIs cascade like
//! tickets: at most one parent and any number of children, to any depth.
//!
//! Anyone signed in can see CIs. Members of a CI's owner group can edit it,
//! and admins can edit any. Creating a CI needs admin rights or membership of
//! the owner group it is created with. Only admins delete CIs and manage kinds.
//!
//! A retired CI is read-only: no edits, no notes, no new children. Retire a
//! CI only once the work on it (e.g. decommissioning) is done; an admin can
//! reactivate it if it was retired by mistake. Each CI has a log of notes,
//! which never email anyone; status changes are logged there too.

use std::collections::HashSet;

use axum::{
    extract::{Path, Query, State},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    tickets::{format_prefixed, parse_prefixed},
    users::{require_admin, User},
    AppState,
};

pub const PREFIX: &str = "CI";
pub const STATUSES: &[&str] = &["active", "maintenance", "retired"];
const MAX_NAME: usize = 200;
const MAX_ATTRIBUTES: usize = 50;
const MAX_ATTRIBUTE_KEY: usize = 64;
const MAX_ATTRIBUTE_VALUE: usize = 1000;

/// 42 -> "CI00042", with the same digit rules as ticket IDs.
pub fn format_id(id: i64) -> String {
    format_prefixed(PREFIX, id)
}

/// Accepts "CI00042", "ci42" or "42".
pub fn parse_id(s: &str) -> Option<i64> {
    parse_prefixed(PREFIX, s)
}

fn path_id(s: &str) -> AppResult<i64> {
    parse_id(s).ok_or(AppError::NotFound)
}

#[derive(sqlx::FromRow)]
struct CiRow {
    id: i64,
    parent_id: Option<i64>,
    name: String,
    kind_id: Option<i64>,
    kind: Option<String>,
    status: String,
    owner_group_id: Option<i64>,
    owner_group: Option<String>,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    contact_email: Option<String>,
    description: String,
    created_at: String,
    updated_at: String,
    child_count: i64,
}

#[derive(Serialize)]
pub struct CiContact {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
}

#[derive(Serialize)]
pub struct Ci {
    /// e.g. "CI00001".
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub kind_id: Option<i64>,
    pub kind: Option<String>,
    pub status: String,
    pub owner_group_id: Option<i64>,
    pub owner_group: Option<String>,
    pub contact: Option<CiContact>,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
    pub child_count: i64,
    /// Whether the signed-in user may edit this CI.
    pub can_edit: bool,
}

const SELECT: &str = "
    SELECT c.id, c.parent_id, c.name, c.kind_id, k.name AS kind, c.status,
           c.owner_group_id, g.name AS owner_group,
           c.contact_id, ct.name AS contact_name, ct.email AS contact_email,
           c.description, c.created_at, c.updated_at,
           (SELECT COUNT(*) FROM cis k2 WHERE k2.parent_id = c.id) AS child_count
    FROM cis c
    LEFT JOIN ci_kinds k ON k.id = c.kind_id
    LEFT JOIN groups g ON g.id = c.owner_group_id
    LEFT JOIN contacts ct ON ct.id = c.contact_id";

/// Who may edit what: admins anything, others CIs owned by their groups.
struct Access {
    admin: bool,
    groups: HashSet<i64>,
}

impl Access {
    async fn of(db: &SqlitePool, me: &User) -> AppResult<Self> {
        let groups: Vec<i64> = sqlx::query_scalar("SELECT group_id FROM group_members WHERE user_id = ?")
            .bind(me.id)
            .fetch_all(db)
            .await?;
        Ok(Self { admin: me.is_admin, groups: groups.into_iter().collect() })
    }

    /// May the user manage a CI owned by `group` (None: no owner group)?
    fn manages(&self, group: Option<i64>) -> bool {
        self.admin || group.is_some_and(|g| self.groups.contains(&g))
    }

    fn ci(&self, r: CiRow) -> Ci {
        Ci {
            id: format_id(r.id),
            parent_id: r.parent_id.map(format_id),
            // Retired CIs are read-only, even for admins.
            can_edit: r.status != "retired" && self.manages(r.owner_group_id),
            name: r.name,
            kind_id: r.kind_id,
            kind: r.kind,
            status: r.status,
            owner_group_id: r.owner_group_id,
            owner_group: r.owner_group,
            contact: match (r.contact_id, r.contact_name) {
                (Some(id), Some(name)) => Some(CiContact { id, name, email: r.contact_email }),
                _ => None,
            },
            description: r.description,
            created_at: r.created_at,
            updated_at: r.updated_at,
            child_count: r.child_count,
        }
    }
}

async fn fetch_row(db: &SqlitePool, id: i64) -> AppResult<CiRow> {
    sqlx::query_as(&format!("{SELECT} WHERE c.id = ?")).bind(id).fetch_optional(db).await?.ok_or(AppError::NotFound)
}

enum Bind {
    Int(i64),
    Text(String),
}

#[derive(Deserialize)]
pub struct ListQuery {
    /// Matches anywhere in the name, case-insensitively, or an exact CI ID.
    pub q: Option<String>,
    pub kind_id: Option<i64>,
    pub status: Option<String>,
    pub owner_group_id: Option<i64>,
    /// A CI ID to list its children, or "none" for top-level CIs only.
    pub parent: Option<String>,
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<Ci>>> {
    let mut sql = format!("{SELECT} WHERE 1=1");
    // Each filter adds a clause with one `?` and the value for it.
    let mut binds: Vec<Bind> = Vec::new();
    if let Some(t) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let is_id = t.get(..PREFIX.len()).is_some_and(|p| p.eq_ignore_ascii_case(PREFIX));
        match parse_id(t).filter(|_| is_id) {
            Some(id) => {
                sql.push_str(" AND c.id = ?");
                binds.push(Bind::Int(id));
            }
            None => {
                sql.push_str(" AND c.name LIKE ? ESCAPE '\\'");
                binds
                    .push(Bind::Text(format!("%{}%", t.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))));
            }
        }
    }
    if let Some(k) = q.kind_id {
        sql.push_str(" AND c.kind_id = ?");
        binds.push(Bind::Int(k));
    }
    if let Some(s) = q.status.as_deref().filter(|s| !s.is_empty()) {
        check_status(s)?;
        sql.push_str(" AND c.status = ?");
        binds.push(Bind::Text(s.into()));
    }
    if let Some(g) = q.owner_group_id {
        sql.push_str(" AND c.owner_group_id = ?");
        binds.push(Bind::Int(g));
    }
    match q.parent.as_deref() {
        None | Some("") => {}
        Some("none") => sql.push_str(" AND c.parent_id IS NULL"),
        Some(p) => {
            let pid = parse_id(p).ok_or_else(|| AppError::BadRequest("bad parent id".into()))?;
            sql.push_str(" AND c.parent_id = ?");
            binds.push(Bind::Int(pid));
        }
    }
    sql.push_str(" ORDER BY c.name COLLATE NOCASE, c.id");
    let mut query = sqlx::query_as::<_, CiRow>(&sql);
    for b in binds {
        query = match b {
            Bind::Int(v) => query.bind(v),
            Bind::Text(v) => query.bind(v),
        };
    }
    let rows = query.fetch_all(&state.db).await?;
    let access = Access::of(&state.db, &me).await?;
    Ok(Json(rows.into_iter().map(|r| access.ci(r)).collect()))
}

#[derive(Serialize, Deserialize, sqlx::FromRow, Clone, PartialEq, Debug)]
pub struct Attribute {
    pub key: String,
    pub value: String,
}

#[derive(Serialize)]
pub struct CiDetail {
    #[serde(flatten)]
    pub ci: Ci,
    /// Root-first chain of ancestors, for the breadcrumb.
    pub ancestors: Vec<Ci>,
    pub children: Vec<Ci>,
    pub attributes: Vec<Attribute>,
    /// Oldest first.
    pub notes: Vec<CiNote>,
    /// Tickets about this CI, newest first.
    pub tickets: Vec<CiTicket>,
    /// Health checks that watch this CI: URL checks and webhook services.
    pub checks: Vec<CiCheck>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct CiCheck {
    /// "monitor" (a URL check) or "webhook" (a service a webhook reports).
    pub kind: String,
    pub name: String,
    /// The webhook's name, for webhook services.
    pub source: Option<String>,
    /// pending, up or down.
    pub state: String,
}

#[derive(Serialize)]
pub struct CiTicket {
    /// e.g. "TICK00001".
    pub id: String,
    pub title: String,
    pub status: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct CiNote {
    pub id: i64,
    /// The author's username; None if their account was deleted.
    pub author: Option<String>,
    pub body: String,
    /// Written by OneTicket (e.g. a status change), not typed by the author.
    pub is_system: bool,
    pub created_at: String,
}

async fn detail(db: &SqlitePool, me: &User, id: i64) -> AppResult<CiDetail> {
    let access = Access::of(db, me).await?;
    let ci = access.ci(fetch_row(db, id).await?);
    let children: Vec<CiRow> =
        sqlx::query_as(&format!("{SELECT} WHERE c.parent_id = ? ORDER BY c.name COLLATE NOCASE"))
            .bind(id)
            .fetch_all(db)
            .await?;
    let ancestors: Vec<CiRow> = sqlx::query_as(&format!(
        "WITH RECURSIVE chain(id, depth) AS (
             SELECT parent_id, 1 FROM cis WHERE id = ? AND parent_id IS NOT NULL
             UNION ALL
             SELECT p.parent_id, chain.depth + 1 FROM cis p JOIN chain ON p.id = chain.id
             WHERE p.parent_id IS NOT NULL AND chain.depth < 100
         )
         {SELECT} JOIN chain ON chain.id = c.id ORDER BY chain.depth DESC"
    ))
    .bind(id)
    .fetch_all(db)
    .await?;
    let attributes = sqlx::query_as("SELECT key, value FROM ci_attributes WHERE ci_id = ? ORDER BY position")
        .bind(id)
        .fetch_all(db)
        .await?;
    let notes = sqlx::query_as(
        "SELECT n.id, u.username AS author, n.body, n.is_system, n.created_at
         FROM ci_notes n LEFT JOIN users u ON u.id = n.author_id
         WHERE n.ci_id = ? ORDER BY n.id",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let tickets: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT t.id, t.title, t.status FROM ticket_cis tc JOIN tickets t ON t.id = tc.ticket_id
         WHERE tc.ci_id = ? ORDER BY t.id DESC",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let checks = sqlx::query_as(
        "SELECT 'monitor' AS kind, name, NULL AS source, state FROM monitors WHERE ci_id = ?1
         UNION ALL
         SELECT 'webhook', s.name, w.name, s.state FROM webhook_services s JOIN webhooks w ON w.id = s.webhook_id
         WHERE s.ci_id = ?1
         ORDER BY 1, 2",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(CiDetail {
        checks,
        tickets: tickets
            .into_iter()
            .map(|(id, title, status)| CiTicket { id: crate::tickets::format_id(id), title, status })
            .collect(),
        ci,
        ancestors: ancestors.into_iter().map(|r| access.ci(r)).collect(),
        children: children.into_iter().map(|r| access.ci(r)).collect(),
        attributes,
        notes,
    })
}

async fn get_one(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<CiDetail>> {
    Ok(Json(detail(&state.db, &me, path_id(&id)?).await?))
}

fn check_status(s: &str) -> AppResult<()> {
    if STATUSES.contains(&s) {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!("status must be one of {}", STATUSES.join(", "))))
    }
}

#[derive(Deserialize)]
pub struct CiInput {
    pub name: String,
    pub kind_id: Option<i64>,
    pub status: Option<String>,
    /// A CI ID, e.g. "CI00001"; empty or null for a top-level CI.
    pub parent_id: Option<String>,
    pub owner_group_id: Option<i64>,
    pub contact_id: Option<i64>,
    #[serde(default)]
    pub description: String,
    /// Replaces all attributes, in order.
    #[serde(default)]
    pub attributes: Vec<Attribute>,
}

/// A checked `CiInput`.
struct Clean {
    name: String,
    kind_id: Option<i64>,
    status: String,
    parent: Option<i64>,
    owner_group_id: Option<i64>,
    contact_id: Option<i64>,
    description: String,
    attributes: Vec<Attribute>,
}

/// Trims and checks attributes: keys are required, unique (ignoring case)
/// and short; empty rows (no key, no value) are dropped.
fn clean_attributes(attrs: &[Attribute]) -> AppResult<Vec<Attribute>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for a in attrs {
        let (key, value) = (a.key.trim(), a.value.trim());
        if key.is_empty() && value.is_empty() {
            continue;
        }
        if key.is_empty() {
            return Err(AppError::BadRequest(format!("the detail \"{value}\" needs a name")));
        }
        if key.chars().count() > MAX_ATTRIBUTE_KEY || value.chars().count() > MAX_ATTRIBUTE_VALUE {
            return Err(AppError::BadRequest(format!(
                "detail names can be up to {MAX_ATTRIBUTE_KEY} characters and values up to {MAX_ATTRIBUTE_VALUE}"
            )));
        }
        if !seen.insert(key.to_lowercase()) {
            return Err(AppError::BadRequest(format!("the detail \"{key}\" is listed twice")));
        }
        out.push(Attribute { key: key.into(), value: value.into() });
    }
    if out.len() > MAX_ATTRIBUTES {
        return Err(AppError::BadRequest(format!("a Configuration Item can have up to {MAX_ATTRIBUTES} details")));
    }
    Ok(out)
}

/// Checks the input against the database. `id` is the CI being edited, so
/// its parent can't be itself or one of its descendants. `keep_parent` is its
/// current parent, which stays allowed even if it has since been retired.
async fn clean(db: &SqlitePool, req: CiInput, id: Option<i64>, keep_parent: Option<i64>) -> AppResult<Clean> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(AppError::BadRequest(format!("name can be up to {MAX_NAME} characters")));
    }
    let status = req.status.as_deref().filter(|s| !s.is_empty()).unwrap_or("active").to_string();
    check_status(&status)?;
    if let Some(k) = req.kind_id {
        let found: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ci_kinds WHERE id = ?)").bind(k).fetch_one(db).await?;
        if !found {
            return Err(AppError::BadRequest("unknown kind".into()));
        }
    }
    if let Some(g) = req.owner_group_id {
        let found: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM groups WHERE id = ?)").bind(g).fetch_one(db).await?;
        if !found {
            return Err(AppError::BadRequest("unknown owner group".into()));
        }
    }
    if let Some(c) = req.contact_id {
        let found: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM contacts WHERE id = ?)").bind(c).fetch_one(db).await?;
        if !found {
            return Err(AppError::BadRequest("unknown contact".into()));
        }
    }
    let parent = match req.parent_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(p) => {
            let pid = parse_id(p).ok_or_else(|| AppError::BadRequest(format!("{p} isn't a Configuration Item ID")))?;
            let status: Option<String> =
                sqlx::query_scalar("SELECT status FROM cis WHERE id = ?").bind(pid).fetch_optional(db).await?;
            match status.as_deref() {
                None => return Err(AppError::BadRequest(format!("{} does not exist", format_id(pid)))),
                // A CI that already sits under it may stay there.
                Some("retired") if keep_parent != Some(pid) => {
                    return Err(AppError::BadRequest(format!(
                        "{} is retired and can't get new children",
                        format_id(pid)
                    )))
                }
                _ => {}
            }
            if let Some(id) = id {
                if creates_cycle(db, id, pid).await? {
                    return Err(AppError::BadRequest(format!(
                        "{} can't be the parent of {}: it is the Configuration Item itself or one of its children",
                        format_id(pid),
                        format_id(id)
                    )));
                }
            }
            Some(pid)
        }
    };
    Ok(Clean {
        name: name.into(),
        kind_id: req.kind_id,
        status,
        parent,
        owner_group_id: req.owner_group_id,
        contact_id: req.contact_id,
        description: req.description,
        attributes: clean_attributes(&req.attributes)?,
    })
}

/// Would making `parent` the parent of `id` create a loop? True when
/// `parent` is `id` or one of its descendants (i.e. `id` is among
/// `parent`'s ancestors, or is `parent`).
async fn creates_cycle(db: &SqlitePool, id: i64, parent: i64) -> AppResult<bool> {
    Ok(sqlx::query_scalar(
        "WITH RECURSIVE up(id, depth) AS (
             SELECT ?1, 0
             UNION ALL
             SELECT c.parent_id, up.depth + 1 FROM cis c JOIN up ON c.id = up.id
             WHERE c.parent_id IS NOT NULL AND up.depth < 1000
         )
         SELECT EXISTS (SELECT 1 FROM up WHERE id = ?2)",
    )
    .bind(parent)
    .bind(id)
    .fetch_one(db)
    .await?)
}

async fn save_attributes(tx: &mut sqlx::SqliteConnection, id: i64, attrs: &[Attribute]) -> AppResult<()> {
    // Only what changed is removed, added or updated (history records each).
    let keys: Vec<&str> = attrs.iter().map(|a| a.key.as_str()).collect();
    sqlx::query("DELETE FROM ci_attributes WHERE ci_id = ? AND key NOT IN (SELECT value FROM json_each(?))")
        .bind(id)
        .bind(serde_json::to_string(&keys).unwrap_or_default())
        .execute(&mut *tx)
        .await?;
    for (position, a) in attrs.iter().enumerate() {
        sqlx::query(
            "INSERT INTO ci_attributes (ci_id, key, value, position) VALUES (?, ?, ?, ?)
             ON CONFLICT (ci_id, key) DO UPDATE SET value = excluded.value, position = excluded.position",
        )
        .bind(id)
        .bind(&a.key)
        .bind(&a.value)
        .bind(position as i64)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

fn not_owner() -> AppError {
    AppError::BadRequest("pick an owner group you are a member of (only admins can give Configuration Items to other groups)".into())
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CiInput>,
) -> AppResult<Json<CiDetail>> {
    let c = clean(&state.db, req, None, None).await?;
    if c.status == "retired" {
        return Err(AppError::BadRequest("a new Configuration Item can't start out retired".into()));
    }
    if !Access::of(&state.db, &me).await?.manages(c.owner_group_id) {
        return Err(not_owner());
    }
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    let id = sqlx::query(
        "INSERT INTO cis (parent_id, name, kind_id, status, owner_group_id, contact_id, description)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(c.parent)
    .bind(&c.name)
    .bind(c.kind_id)
    .bind(&c.status)
    .bind(c.owner_group_id)
    .bind(c.contact_id)
    .bind(&c.description)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    save_attributes(&mut tx, id, &c.attributes).await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(detail(&state.db, &me, id).await?))
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<CiInput>,
) -> AppResult<Json<CiDetail>> {
    let id = path_id(&id)?;
    let current = fetch_row(&state.db, id).await?;
    let access = Access::of(&state.db, &me).await?;
    if !access.manages(current.owner_group_id) {
        return Err(AppError::Forbidden);
    }
    ensure_not_retired(&current)?;
    let c = clean(&state.db, req, Some(id), current.parent_id).await?;
    // Handing a CI to another group is fine, but not to one you aren't in:
    // you'd lose it straight away.
    if c.owner_group_id != current.owner_group_id && !access.manages(c.owner_group_id) {
        return Err(not_owner());
    }
    if c.status == "retired" {
        ensure_no_open_tickets(&state.db, id).await?;
    }
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    sqlx::query(
        "UPDATE cis SET parent_id = ?, name = ?, kind_id = ?, status = ?, owner_group_id = ?, contact_id = ?,
                description = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?",
    )
    .bind(c.parent)
    .bind(&c.name)
    .bind(c.kind_id)
    .bind(&c.status)
    .bind(c.owner_group_id)
    .bind(c.contact_id)
    .bind(&c.description)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    save_attributes(&mut tx, id, &c.attributes).await?;
    if c.status != current.status {
    }
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(detail(&state.db, &me, id).await?))
}

/// Refuses to retire a CI that open tickets are about (409): finish the
/// work (e.g. decommissioning) first.
async fn ensure_no_open_tickets(db: &SqlitePool, id: i64) -> AppResult<()> {
    let open: Vec<i64> = sqlx::query_scalar(
        "SELECT t.id FROM ticket_cis tc JOIN tickets t ON t.id = tc.ticket_id
         WHERE tc.ci_id = ? AND t.status NOT IN ('resolved', 'closed') ORDER BY t.id",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    if open.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = open.iter().take(5).map(|t| crate::tickets::format_id(*t)).collect();
    let more = if open.len() > 5 { format!(" and {} more", open.len() - 5) } else { String::new() };
    Err(AppError::Conflict(format!(
        "{} can't be retired while open tickets are about it: {}{more}. Resolve them first.",
        format_id(id),
        list.join(", ")
    )))
}

/// Refuses any change to a retired CI (409).
fn ensure_not_retired(ci: &CiRow) -> AppResult<()> {
    if ci.status == "retired" {
        return Err(AppError::Conflict(format!("{} is retired and read-only", format_id(ci.id))));
    }
    Ok(())
}

/// POST /api/cis/{id}/reactivate (admin): undoes a retirement made by
/// mistake, back to active, and logs it.
async fn reactivate(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<CiDetail>> {
    require_admin(&me)?;
    let id = path_id(&id)?;
    let current = fetch_row(&state.db, id).await?;
    if current.status != "retired" {
        return Err(AppError::BadRequest(format!("{} isn't retired", format_id(id))));
    }
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    sqlx::query("UPDATE cis SET status = 'active', updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(detail(&state.db, &me, id).await?))
}

#[derive(Deserialize)]
pub struct NoteInput {
    pub body: String,
}

/// POST /api/cis/{id}/notes: anyone signed in can add to a CI's log, unless
/// the CI is retired. Notes never email anyone.
async fn add_note(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<NoteInput>,
) -> AppResult<Json<CiDetail>> {
    let id = path_id(&id)?;
    ensure_not_retired(&fetch_row(&state.db, id).await?)?;
    let body = req.body.trim();
    if body.is_empty() {
        return Err(AppError::BadRequest("the note is empty".into()));
    }
    if body.len() > 20_000 {
        return Err(AppError::BadRequest("the note is too long".into()));
    }
    sqlx::query("INSERT INTO ci_notes (ci_id, author_id, body) VALUES (?, ?, ?)")
        .bind(id)
        .bind(me.id)
        .bind(body)
        .execute(&state.db)
        .await?;
    Ok(Json(detail(&state.db, &me, id).await?))
}

/// The one CI, not retired, whose name is `name` (ignoring case); None if
/// there is none or more than one. Health checks use it to find their CI.
pub async fn match_by_name(tx: &mut sqlx::SqliteConnection, name: &str) -> AppResult<Option<i64>> {
    let ids: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM cis WHERE name = ? COLLATE NOCASE AND status != 'retired' LIMIT 2")
            .bind(name.trim())
            .fetch_all(&mut *tx)
            .await?;
    Ok(if ids.len() == 1 { Some(ids[0]) } else { None })
}

/// Whether CI `ci` is in maintenance: its health checks log outages on the
/// CI but don't open or reopen tickets.
pub async fn in_maintenance(tx: &mut sqlx::SqliteConnection, ci: Option<i64>) -> AppResult<bool> {
    let Some(ci) = ci else { return Ok(false) };
    Ok(sqlx::query_scalar("SELECT status = 'maintenance' FROM cis WHERE id = ?")
        .bind(ci)
        .fetch_optional(&mut *tx)
        .await?
        .unwrap_or(false))
}

/// Writes a note by OneTicket on a CI (e.g. an outage during maintenance).
pub async fn system_note(tx: &mut sqlx::SqliteConnection, ci: i64, body: &str) -> AppResult<()> {
    sqlx::query("INSERT INTO ci_notes (ci_id, body, is_system) VALUES (?, ?, 1)").bind(ci).bind(body).execute(&mut *tx).await?;
    Ok(())
}

/// Adds a CI to a ticket (at the end), unless it is already there or the CI
/// is retired. Returns whether the CI is now on the ticket.
pub async fn link_to_ticket(tx: &mut sqlx::SqliteConnection, ticket_id: i64, ci_id: i64) -> AppResult<bool> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM cis WHERE id = ?").bind(ci_id).fetch_optional(&mut *tx).await?;
    match status.as_deref() {
        None | Some("retired") => return Ok(false),
        _ => {}
    }
    sqlx::query(
        "INSERT OR IGNORE INTO ticket_cis (ticket_id, ci_id, position)
         VALUES (?1, ?2, (SELECT COALESCE(MAX(position) + 1, 0) FROM ticket_cis WHERE ticket_id = ?1))",
    )
    .bind(ticket_id)
    .bind(ci_id)
    .execute(&mut *tx)
    .await?;
    Ok(true)
}

/// DELETE /api/cis/{id} (admin). Its children move up to its parent, so the
/// chain doesn't break.
async fn delete(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<String>) -> AppResult<()> {
    require_admin(&me)?;
    let id = path_id(&id)?;
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    let parent: Option<i64> = sqlx::query_scalar::<_, Option<i64>>("SELECT parent_id FROM cis WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound)?;
    sqlx::query("UPDATE cis SET parent_id = ? WHERE parent_id = ?").bind(parent).bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM cis WHERE id = ?").bind(id).execute(&mut *tx).await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).put(update).delete(delete))
        .route("/{id}/notes", axum::routing::post(add_note))
        .route("/{id}/reactivate", axum::routing::post(reactivate))
        .route("/{id}/history", get(crate::audit::ci_history))
}

// ---------------------------------------------------------------------------
// Kinds (admin-managed list)

#[derive(Serialize, sqlx::FromRow)]
pub struct Kind {
    pub id: i64,
    pub name: String,
    /// How many CIs have this kind.
    pub ci_count: i64,
}

const KIND_SELECT: &str =
    "SELECT k.id, k.name, (SELECT COUNT(*) FROM cis c WHERE c.kind_id = k.id) AS ci_count FROM ci_kinds k";

async fn fetch_kind(db: &SqlitePool, id: i64) -> AppResult<Kind> {
    sqlx::query_as(&format!("{KIND_SELECT} WHERE k.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)
}

async fn list_kinds(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Vec<Kind>>> {
    Ok(Json(sqlx::query_as(&format!("{KIND_SELECT} ORDER BY k.name COLLATE NOCASE")).fetch_all(&state.db).await?))
}

#[derive(Deserialize)]
pub struct KindInput {
    pub name: String,
}

fn kind_name(req: &KindInput) -> AppResult<&str> {
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::BadRequest("a kind needs a name of up to 100 characters".into()));
    }
    Ok(name)
}

fn kind_unique(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => AppError::Conflict("that kind already exists".into()),
        other => other.into(),
    }
}

async fn create_kind(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<KindInput>,
) -> AppResult<Json<Kind>> {
    require_admin(&me)?;
    let id = sqlx::query("INSERT INTO ci_kinds (name) VALUES (?)")
        .bind(kind_name(&req)?)
        .execute(&state.db)
        .await
        .map_err(kind_unique)?
        .last_insert_rowid();
    Ok(Json(fetch_kind(&state.db, id).await?))
}

async fn rename_kind(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<KindInput>,
) -> AppResult<Json<Kind>> {
    require_admin(&me)?;
    let res = sqlx::query("UPDATE ci_kinds SET name = ? WHERE id = ?")
        .bind(kind_name(&req)?)
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(kind_unique)?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(fetch_kind(&state.db, id).await?))
}

/// Refused while CIs use the kind: change theirs first.
async fn delete_kind(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<()> {
    require_admin(&me)?;
    let kind = fetch_kind(&state.db, id).await?;
    if kind.ci_count > 0 {
        return Err(AppError::Conflict(format!(
            "{} is used by {} Configuration Item(s); give them another kind first",
            kind.name, kind.ci_count
        )));
    }
    sqlx::query("DELETE FROM ci_kinds WHERE id = ?").bind(id).execute(&state.db).await?;
    Ok(())
}

pub fn kinds_router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_kinds).post(create_kind))
        .route("/{id}", axum::routing::put(rename_kind).delete(delete_kind))
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;

    #[test]
    fn formats_and_parses_ids() {
        assert_eq!(format_id(1), "CI00001");
        assert_eq!(format_id(12345), "CI012345");
        assert_eq!(parse_id("CI00042"), Some(42));
        assert_eq!(parse_id("ci42"), Some(42));
        assert_eq!(parse_id("42"), Some(42));
        assert_eq!(parse_id("CI"), None);
        assert_eq!(parse_id("TICK00001"), None);
    }

    #[test]
    fn cleans_attributes() {
        let a = |k: &str, v: &str| Attribute { key: k.into(), value: v.into() };
        assert_eq!(
            clean_attributes(&[a(" IP ", " 10.0.0.1 "), a("", ""), a("Serial", "")]).unwrap(),
            vec![a("IP", "10.0.0.1"), a("Serial", "")]
        );
        assert!(clean_attributes(&[a("", "orphan value")]).is_err());
        assert!(clean_attributes(&[a("IP", "1"), a("ip", "2")]).is_err());
        assert!(clean_attributes(&[a(&"k".repeat(MAX_ATTRIBUTE_KEY + 1), "v")]).is_err());
    }

    #[tokio::test]
    async fn refuses_cycles() {
        let db = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        // 1 <- 2 <- 3 (3's parent is 2, 2's parent is 1); 4 stands alone.
        for (name, parent) in [("a", None), ("b", Some(1)), ("c", Some(2)), ("d", None)] {
            sqlx::query("INSERT INTO cis (name, parent_id) VALUES (?, ?)")
                .bind(name)
                .bind(parent)
                .execute(&db)
                .await
                .unwrap();
        }
        assert!(creates_cycle(&db, 1, 1).await.unwrap()); // itself
        assert!(creates_cycle(&db, 1, 3).await.unwrap()); // its grandchild
        assert!(creates_cycle(&db, 2, 3).await.unwrap()); // its child
        assert!(!creates_cycle(&db, 3, 1).await.unwrap()); // an ancestor is fine
        assert!(!creates_cycle(&db, 1, 4).await.unwrap()); // unrelated
    }

    #[test]
    fn access_rules() {
        let user = Access { admin: false, groups: [7].into() };
        assert!(user.manages(Some(7)));
        assert!(!user.manages(Some(8)));
        assert!(!user.manages(None));
        let admin = Access { admin: true, groups: HashSet::new() };
        assert!(admin.manages(None) && admin.manages(Some(8)));
    }
}
