//! Groups: named sets of users. A group with `grants_admin` makes its members
//! administrators (the built-in "Administrators" group). A group with
//! `is_assignment` is an assignment group: tickets can be assigned to it. Groups can be mapped
//! to OIDC groups/roles, so membership follows the identity provider.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete as delete_route, get, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::{ensure_admin_remains, require_admin, User, USER_SELECT},
    AppState,
};

#[derive(Serialize, sqlx::FromRow)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub grants_admin: bool,
    /// Tickets can be assigned to this group.
    pub is_assignment: bool,
    pub is_system: bool,
    pub created_at: String,
    pub member_count: i64,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Member {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub user: User,
    /// 'manual' or 'oidc:<provider id>'.
    pub source: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Mapping {
    pub id: i64,
    pub provider_id: i64,
    pub provider_name: String,
    pub oidc_group: String,
}

#[derive(Serialize)]
pub struct GroupDetail {
    #[serde(flatten)]
    pub group: Group,
    pub members: Vec<Member>,
    pub oidc_mappings: Vec<Mapping>,
}

const SELECT: &str = "SELECT g.id, g.name, g.description, g.grants_admin, g.is_assignment, g.is_system, g.created_at,
    (SELECT COUNT(*) FROM group_members m WHERE m.group_id = g.id) AS member_count
    FROM groups g";

async fn detail(db: &SqlitePool, id: i64) -> AppResult<GroupDetail> {
    let group: Group = sqlx::query_as(&format!("{SELECT} WHERE g.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)?;
    let user_select = USER_SELECT.replace("FROM (SELECT", ", gm.source FROM (SELECT");
    let members = sqlx::query_as(&format!(
        "{user_select} JOIN group_members gm ON gm.user_id = u.id WHERE gm.group_id = ? ORDER BY u.username"
    ))
    .bind(id)
    .fetch_all(db)
    .await?;
    let oidc_mappings = sqlx::query_as(
        "SELECT m.id, m.provider_id, p.name AS provider_name, m.oidc_group
         FROM group_oidc_mappings m JOIN oidc_providers p ON p.id = m.provider_id
         WHERE m.group_id = ? ORDER BY p.name, m.oidc_group",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(GroupDetail { group, members, oidc_mappings })
}

fn unique_name(e: sqlx::Error, name: &str) -> AppError {
    match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => {
            AppError::Conflict(format!("a group named '{name}' already exists"))
        }
        e => e.into(),
    }
}

async fn list(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Vec<Group>>> {
    Ok(Json(sqlx::query_as(&format!("{SELECT} ORDER BY g.is_system DESC, g.name")).fetch_all(&state.db).await?))
}

async fn get_one(State(state): State<AppState>, _u: CurrentUser, Path(id): Path<i64>) -> AppResult<Json<GroupDetail>> {
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Deserialize)]
pub struct GroupInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub grants_admin: Option<bool>,
    pub is_assignment: Option<bool>,
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<GroupInput>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    let name = req.name.as_deref().map(str::trim).unwrap_or_default();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    let res = sqlx::query("INSERT INTO groups (name, description, grants_admin, is_assignment) VALUES (?, ?, ?, ?)")
        .bind(name)
        .bind(req.description.unwrap_or_default().trim())
        .bind(req.grants_admin.unwrap_or(false))
        .bind(req.is_assignment.unwrap_or(false))
        .execute(&state.db)
        .await
        .map_err(|e| unique_name(e, name))?;
    Ok(Json(detail(&state.db, res.last_insert_rowid()).await?))
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<GroupInput>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    let current = detail(&state.db, id).await?.group;
    if current.is_system && req.grants_admin == Some(false) {
        return Err(AppError::BadRequest("the Administrators group always grants admin".into()));
    }
    let name = req.name.as_deref().map(str::trim).unwrap_or(&current.name).to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("name cannot be empty".into()));
    }
    let description = req.description.map(|d| d.trim().to_string()).unwrap_or(current.description);
    let mut tx = state.db.begin().await?;
    // Turning is_assignment off leaves tickets already assigned to the group
    // as they are; it just can't be picked for tickets any more.
    sqlx::query("UPDATE groups SET name = ?, description = ?, grants_admin = ?, is_assignment = ? WHERE id = ?")
        .bind(&name)
        .bind(description)
        .bind(req.grants_admin.unwrap_or(current.grants_admin))
        .bind(req.is_assignment.unwrap_or(current.is_assignment))
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| unique_name(e, &name))?;
    ensure_admin_remains(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(detail(&state.db, id).await?))
}

async fn delete(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    require_admin(&me)?;
    if detail(&state.db, id).await?.group.is_system {
        return Err(AppError::BadRequest("built-in groups can't be deleted".into()));
    }
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM groups WHERE id = ?").bind(id).execute(&mut *tx).await?;
    ensure_admin_remains(&mut tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_member(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, user_id)): Path<(i64, i64)>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    detail(&state.db, id).await?;
    User::by_id(&state.db, user_id).await?.ok_or(AppError::NotFound)?;
    // Adding by hand turns an OIDC-synced membership into a manual one, so a
    // later sync won't remove it.
    sqlx::query(
        "INSERT INTO group_members (group_id, user_id, source) VALUES (?, ?, 'manual')
         ON CONFLICT(group_id, user_id) DO UPDATE SET source = 'manual'",
    )
    .bind(id)
    .bind(user_id)
    .execute(&state.db)
    .await?;
    Ok(Json(detail(&state.db, id).await?))
}

async fn remove_member(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, user_id)): Path<(i64, i64)>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM group_members WHERE group_id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    ensure_admin_remains(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Deserialize)]
pub struct MappingInput {
    pub provider_id: i64,
    pub oidc_group: String,
}

async fn add_mapping(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<MappingInput>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    detail(&state.db, id).await?;
    let oidc_group = req.oidc_group.trim();
    if oidc_group.is_empty() {
        return Err(AppError::BadRequest("OIDC group is required".into()));
    }
    let res = sqlx::query("INSERT INTO group_oidc_mappings (group_id, provider_id, oidc_group) VALUES (?, ?, ?)")
        .bind(id)
        .bind(req.provider_id)
        .bind(oidc_group)
        .execute(&state.db)
        .await;
    match res {
        Ok(_) => {}
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(AppError::Conflict("that mapping already exists".into()))
        }
        Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => {
            return Err(AppError::BadRequest("unknown OIDC provider".into()))
        }
        Err(e) => return Err(e.into()),
    }
    Ok(Json(detail(&state.db, id).await?))
}

/// Removing a mapping leaves existing memberships alone; they are cleaned up
/// the next time each user signs in through that provider.
async fn remove_mapping(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, mapping_id)): Path<(i64, i64)>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    sqlx::query("DELETE FROM group_oidc_mappings WHERE id = ? AND group_id = ?")
        .bind(mapping_id)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Json(detail(&state.db, id).await?))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).patch(update).delete(delete))
        .route("/{id}/members/{user_id}", put(add_member).delete(remove_member))
        .route("/{id}/oidc-mappings", post(add_mapping))
        .route("/{id}/oidc-mappings/{mapping_id}", delete_route(remove_mapping))
}
