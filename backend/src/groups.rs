//! Groups: named sets of users. For now they're for organising people;
//! later they can be used for assigning tickets to a team.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::{User, USER_COLS},
    AppState,
};

#[derive(Serialize, sqlx::FromRow)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub created_at: String,
    pub member_count: i64,
}

#[derive(Serialize)]
pub struct GroupDetail {
    #[serde(flatten)]
    pub group: Group,
    pub members: Vec<User>,
}

const SELECT: &str = "SELECT g.id, g.name, g.description, g.created_at,
    (SELECT COUNT(*) FROM group_members m WHERE m.group_id = g.id) AS member_count
    FROM groups g";

fn require_admin(me: &User) -> AppResult<()> {
    if me.is_admin {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

async fn detail(db: &SqlitePool, id: i64) -> AppResult<GroupDetail> {
    let group: Group = sqlx::query_as(&format!("{SELECT} WHERE g.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)?;
    let cols = USER_COLS.split(", ").map(|c| format!("u.{}", c.trim())).collect::<Vec<_>>().join(", ");
    let members = sqlx::query_as(&format!(
        "SELECT {cols} FROM users u JOIN group_members m ON m.user_id = u.id
         WHERE m.group_id = ? ORDER BY u.username"
    ))
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(GroupDetail { group, members })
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
    Ok(Json(sqlx::query_as(&format!("{SELECT} ORDER BY g.name")).fetch_all(&state.db).await?))
}

async fn get_one(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<GroupDetail>> {
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Deserialize)]
pub struct GroupInput {
    pub name: Option<String>,
    pub description: Option<String>,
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
    let res = sqlx::query("INSERT INTO groups (name, description) VALUES (?, ?)")
        .bind(name)
        .bind(req.description.unwrap_or_default().trim())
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
    let name = req.name.as_deref().map(str::trim).unwrap_or(&current.name).to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("name cannot be empty".into()));
    }
    let description = req.description.map(|d| d.trim().to_string()).unwrap_or(current.description);
    sqlx::query("UPDATE groups SET name = ?, description = ? WHERE id = ?")
        .bind(&name)
        .bind(description)
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| unique_name(e, &name))?;
    Ok(Json(detail(&state.db, id).await?))
}

async fn delete(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    require_admin(&me)?;
    let r = sqlx::query("DELETE FROM groups WHERE id = ?").bind(id).execute(&state.db).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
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
    sqlx::query("INSERT OR IGNORE INTO group_members (group_id, user_id) VALUES (?, ?)")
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
    sqlx::query("DELETE FROM group_members WHERE group_id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    Ok(Json(detail(&state.db, id).await?))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).patch(update).delete(delete))
        .route("/{id}/members/{user_id}", put(add_member).delete(remove_member))
}
