use axum::{extract::State, routing::get, Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::{password, CurrentUser},
    config::Config,
    error::{AppError, AppResult},
    AppState,
};

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub auth_provider: String,
    pub is_admin: bool,
    pub created_at: String,
}

const USER_COLS: &str = "id, username, display_name, email, auth_provider, is_admin, created_at";

impl User {
    pub async fn by_id(db: &SqlitePool, id: i64) -> sqlx::Result<Option<User>> {
        sqlx::query_as(&format!("SELECT {USER_COLS} FROM users WHERE id = ?"))
            .bind(id)
            .fetch_optional(db)
            .await
    }
}

pub async fn create_local(
    db: &SqlitePool,
    username: &str,
    password_plain: &str,
    display_name: Option<&str>,
    is_admin: bool,
) -> AppResult<i64> {
    let username = username.trim();
    if username.is_empty() {
        return Err(AppError::BadRequest("username is required".into()));
    }
    if password_plain.len() < password::MIN_LENGTH {
        return Err(AppError::BadRequest(format!(
            "password must be at least {} characters",
            password::MIN_LENGTH
        )));
    }
    let pw = password_plain.to_string();
    let phc = tokio::task::spawn_blocking(move || password::hash(&pw))
        .await
        .map_err(|e| AppError::Internal(e.into()))??;
    let res = sqlx::query(
        "INSERT INTO users (username, display_name, password_hash, auth_provider, is_admin)
         VALUES (?, ?, ?, 'local', ?)",
    )
    .bind(username)
    .bind(display_name)
    .bind(phc)
    .bind(is_admin)
    .execute(db)
    .await;
    match res {
        Ok(r) => Ok(r.last_insert_rowid()),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            Err(AppError::Conflict(format!("username '{username}' is taken")))
        }
        Err(e) => Err(e.into()),
    }
}

/// On first start with an empty users table, create an admin from
/// ADMIN_USERNAME / ADMIN_PASSWORD.
pub async fn bootstrap_admin(db: &SqlitePool, config: &Config) -> anyhow::Result<()> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users").fetch_one(db).await?;
    if count > 0 {
        return Ok(());
    }
    match (&config.admin_username, &config.admin_password) {
        (Some(u), Some(p)) => {
            create_local(db, u, p, Some("Administrator"), true)
                .await
                .map_err(|e| anyhow::anyhow!("creating bootstrap admin: {e}"))?;
            tracing::info!("created initial admin user '{u}'");
        }
        _ => tracing::warn!("no users exist; set ADMIN_USERNAME and ADMIN_PASSWORD to create one"),
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct CreateUser {
    pub username: String,
    pub password: String,
    pub display_name: Option<String>,
    #[serde(default)]
    pub is_admin: bool,
}

async fn list(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Vec<User>>> {
    let users = sqlx::query_as(&format!("SELECT {USER_COLS} FROM users ORDER BY username"))
        .fetch_all(&state.db)
        .await?;
    Ok(Json(users))
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CreateUser>,
) -> AppResult<Json<User>> {
    if !me.is_admin {
        return Err(AppError::Forbidden);
    }
    let id = create_local(&state.db, &req.username, &req.password, req.display_name.as_deref(), req.is_admin)
        .await?;
    Ok(Json(User::by_id(&state.db, id).await?.ok_or(AppError::NotFound)?))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(list).post(create))
}
