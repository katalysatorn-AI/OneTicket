//! Queues: saved ticket queries. A queue is a name and a query in search
//! syntax (`is:open group:"Service desk" assigned:none`); its tickets are
//! whatever the query matches right now, for whoever looks (so `assigned:me`
//! means the viewer). Anyone can create a queue. Its owner can share it with
//! users and groups, who then see it too; only the owner (or an admin) can
//! change or delete it.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    search,
    tickets,
    users::User,
    AppState,
};

const MAX_NAME: usize = 100;
const MAX_QUERY: usize = 1000;

#[derive(Serialize, Clone)]
pub struct Named {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct QueueView {
    pub id: i64,
    pub name: String,
    pub query: String,
    pub owner_id: Option<i64>,
    /// The owner's name; None if the account was deleted.
    pub owner: Option<String>,
    /// The viewer may change, share or delete it (owner or admin).
    pub can_edit: bool,
    pub shared_users: Vec<Named>,
    pub shared_groups: Vec<Named>,
    /// How many tickets match now.
    pub count: usize,
    /// Problems with the query, e.g. a name that matches nobody.
    pub warnings: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    name: String,
    query: String,
    owner_id: Option<i64>,
    owner: Option<String>,
}

const SELECT: &str = "SELECT q.id, q.name, q.query, q.owner_id,
    COALESCE(NULLIF(u.display_name, ''), u.username) AS owner
    FROM queues q LEFT JOIN users u ON u.id = q.owner_id";

/// Visible to user ?1: their own, or shared with them or a group they're in.
const VISIBLE: &str = "(q.owner_id = ?1 OR EXISTS (
    SELECT 1 FROM queue_shares s WHERE s.queue_id = q.id AND (s.user_id = ?1
        OR s.group_id IN (SELECT group_id FROM group_members WHERE user_id = ?1))))";

fn can_edit(me: &User, row: &Row) -> bool {
    me.is_admin || row.owner_id == Some(me.id)
}

/// The queue if `me` may see it (admins may see any), else 404.
async fn visible_row(db: &SqlitePool, me: &User, id: i64) -> AppResult<Row> {
    let row: Option<Row> = if me.is_admin {
        sqlx::query_as(&format!("{SELECT} WHERE q.id = ?")).bind(id).fetch_optional(db).await?
    } else {
        sqlx::query_as(&format!("{SELECT} WHERE q.id = ?2 AND {VISIBLE}"))
            .bind(me.id)
            .bind(id)
            .fetch_optional(db)
            .await?
    };
    row.ok_or(AppError::NotFound)
}

/// The queue if `me` may change it: 404 if they can't see it, 403 if they
/// can see but not change it.
async fn editable_row(db: &SqlitePool, me: &User, id: i64) -> AppResult<Row> {
    let row = visible_row(db, me, id).await?;
    if !can_edit(me, &row) {
        return Err(AppError::Forbidden);
    }
    Ok(row)
}

async fn views(state: &AppState, me: &User, rows: Vec<Row>) -> AppResult<Vec<QueueView>> {
    let queries: Vec<&str> = rows.iter().map(|r| r.query.as_str()).collect();
    let results = search::ticket_queries(state, me, &queries).await?;
    let mut out = Vec::new();
    for (row, (ids, warnings)) in rows.into_iter().zip(results) {
        let shared_users = sqlx::query_as::<_, (i64, String)>(
            "SELECT u.id, COALESCE(NULLIF(u.display_name, ''), u.username) FROM queue_shares s
             JOIN users u ON u.id = s.user_id WHERE s.queue_id = ? ORDER BY 2 COLLATE NOCASE",
        )
        .bind(row.id)
        .fetch_all(&state.db)
        .await?;
        let shared_groups = sqlx::query_as::<_, (i64, String)>(
            "SELECT g.id, g.name FROM queue_shares s JOIN groups g ON g.id = s.group_id
             WHERE s.queue_id = ? ORDER BY 2 COLLATE NOCASE",
        )
        .bind(row.id)
        .fetch_all(&state.db)
        .await?;
        out.push(QueueView {
            can_edit: can_edit(me, &row),
            id: row.id,
            name: row.name,
            query: row.query,
            owner_id: row.owner_id,
            owner: row.owner,
            shared_users: shared_users.into_iter().map(|(id, name)| Named { id, name }).collect(),
            shared_groups: shared_groups.into_iter().map(|(id, name)| Named { id, name }).collect(),
            count: ids.len(),
            warnings,
        });
    }
    Ok(out)
}

/// GET /api/queues: the queues the user owns or that are shared with them.
async fn list(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<QueueView>>> {
    let rows: Vec<Row> = sqlx::query_as(&format!("{SELECT} WHERE {VISIBLE} ORDER BY q.name COLLATE NOCASE, q.id"))
        .bind(me.id)
        .fetch_all(&state.db)
        .await?;
    Ok(Json(views(&state, &me, rows).await?))
}

async fn get_one(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<QueueView>> {
    let row = visible_row(&state.db, &me, id).await?;
    Ok(Json(views(&state, &me, vec![row]).await?.remove(0)))
}

/// One page of a queue's tickets (or a query's, in the queue editor).
async fn tickets_for(state: &AppState, me: &User, query: &str, pq: &tickets::PageQuery) -> AppResult<tickets::Page> {
    let (ids, warnings) = search::ticket_queries(state, me, &[query]).await?.remove(0);
    let mut page = tickets::page(&state.db, Some(&ids), Vec::new(), Vec::new(), pq, "-updated").await?;
    page.warnings = warnings;
    Ok(page)
}

/// GET /api/queues/{id}/tickets: one page of the queue's tickets, newest
/// change first unless `sort` says otherwise.
async fn queue_tickets(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Query(pq): Query<tickets::PageQuery>,
) -> AppResult<Json<tickets::Page>> {
    let row = visible_row(&state.db, &me, id).await?;
    Ok(Json(tickets_for(&state, &me, &row.query, &pq).await?))
}

#[derive(Deserialize)]
pub struct PreviewParams {
    #[serde(default)]
    q: String,
    #[serde(flatten)]
    page: tickets::PageQuery,
}

/// GET /api/queues/preview?q=: the tickets a query would show, for the
/// queue editor.
async fn preview(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(p): Query<PreviewParams>,
) -> AppResult<Json<tickets::Page>> {
    Ok(Json(tickets_for(&state, &me, &p.q, &p.page).await?))
}

#[derive(Deserialize)]
pub struct QueueInput {
    pub name: Option<String>,
    pub query: Option<String>,
    /// Replaces who the queue is shared with.
    pub user_ids: Option<Vec<i64>>,
    pub group_ids: Option<Vec<i64>>,
}

fn clean_name(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(AppError::BadRequest(format!("name is longer than {MAX_NAME} characters")));
    }
    Ok(name.to_string())
}

fn clean_query(query: &str) -> AppResult<String> {
    let query = query.trim();
    if query.is_empty() {
        return Err(AppError::BadRequest("query is required".into()));
    }
    if query.chars().count() > MAX_QUERY {
        return Err(AppError::BadRequest(format!("query is longer than {MAX_QUERY} characters")));
    }
    Ok(query.to_string())
}

/// Replaces the queue's shares. Unknown users or groups are refused; the
/// owner is skipped (they see it anyway).
async fn set_shares(
    tx: &mut sqlx::SqliteConnection,
    queue: i64,
    owner: Option<i64>,
    users: &[i64],
    groups: &[i64],
) -> AppResult<()> {
    let count = |table: &'static str, ids: &[i64]| {
        let sql = format!("SELECT COUNT(DISTINCT id) FROM {table} WHERE id IN (SELECT value FROM json_each(?))");
        (
            sql,
            serde_json::to_string(ids).unwrap_or_default(),
            ids.iter().collect::<std::collections::HashSet<_>>().len(),
        )
    };
    for (table, ids, what) in [("users", users, "user"), ("groups", groups, "group")] {
        let (sql, json, want) = count(table, ids);
        let found: i64 = sqlx::query_scalar(&sql).bind(json).fetch_one(&mut *tx).await?;
        if found as usize != want {
            return Err(AppError::BadRequest(format!("unknown {what}")));
        }
    }
    sqlx::query("DELETE FROM queue_shares WHERE queue_id = ?").bind(queue).execute(&mut *tx).await?;
    for &u in users.iter().filter(|u| Some(**u) != owner) {
        sqlx::query("INSERT OR IGNORE INTO queue_shares (queue_id, user_id) VALUES (?, ?)")
            .bind(queue)
            .bind(u)
            .execute(&mut *tx)
            .await?;
    }
    for &g in groups {
        sqlx::query("INSERT OR IGNORE INTO queue_shares (queue_id, group_id) VALUES (?, ?)")
            .bind(queue)
            .bind(g)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<QueueInput>,
) -> AppResult<Json<QueueView>> {
    let name = clean_name(req.name.as_deref().unwrap_or_default())?;
    let query = clean_query(req.query.as_deref().unwrap_or_default())?;
    let mut tx = state.db.begin().await?;
    let id = sqlx::query("INSERT INTO queues (name, query, owner_id) VALUES (?, ?, ?)")
        .bind(&name)
        .bind(&query)
        .bind(me.id)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    set_shares(
        &mut tx,
        id,
        Some(me.id),
        req.user_ids.as_deref().unwrap_or(&[]),
        req.group_ids.as_deref().unwrap_or(&[]),
    )
    .await?;
    tx.commit().await?;
    let row = visible_row(&state.db, &me, id).await?;
    Ok(Json(views(&state, &me, vec![row]).await?.remove(0)))
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<QueueInput>,
) -> AppResult<Json<QueueView>> {
    let row = editable_row(&state.db, &me, id).await?;
    let name = match &req.name {
        Some(n) => clean_name(n)?,
        None => row.name.clone(),
    };
    let query = match &req.query {
        Some(q) => clean_query(q)?,
        None => row.query.clone(),
    };
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "UPDATE queues SET name = ?, query = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
    )
    .bind(&name)
    .bind(&query)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if req.user_ids.is_some() || req.group_ids.is_some() {
        let current: Vec<(Option<i64>, Option<i64>)> =
            sqlx::query_as("SELECT user_id, group_id FROM queue_shares WHERE queue_id = ?")
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
        let users = req.user_ids.clone().unwrap_or_else(|| current.iter().filter_map(|(u, _)| *u).collect());
        let groups = req.group_ids.clone().unwrap_or_else(|| current.iter().filter_map(|(_, g)| *g).collect());
        set_shares(&mut tx, id, row.owner_id, &users, &groups).await?;
    }
    tx.commit().await?;
    let row = visible_row(&state.db, &me, id).await?;
    Ok(Json(views(&state, &me, vec![row]).await?.remove(0)))
}

async fn delete(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    editable_row(&state.db, &me, id).await?;
    sqlx::query("DELETE FROM queues WHERE id = ?").bind(id).execute(&state.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/preview", get(preview))
        .route("/{id}", get(get_one).patch(update).delete(delete))
        .route("/{id}/tickets", get(queue_tickets))
}
