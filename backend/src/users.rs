use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
    Json, Router,
};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::{password, session::COOKIE_NAME, CurrentUser},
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
    pub job_title: Option<String>,
    pub department: Option<String>,
    pub phone: Option<String>,
    pub auth_provider: String,
    pub is_admin: bool,
    pub is_active: bool,
    pub created_at: String,
}

pub const USER_COLS: &str = "id, username, display_name, email, job_title, department, phone, \
                             auth_provider, is_admin, is_active, created_at";

impl User {
    pub async fn by_id(db: &SqlitePool, id: i64) -> sqlx::Result<Option<User>> {
        sqlx::query_as(&format!("SELECT {USER_COLS} FROM users WHERE id = ?"))
            .bind(id)
            .fetch_optional(db)
            .await
    }
}

/// Profile fields shared by create and update. Empty strings are stored as NULL.
#[derive(Deserialize, Default)]
pub struct Profile {
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub job_title: Option<String>,
    pub department: Option<String>,
    pub phone: Option<String>,
}

fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn check_password(p: &str) -> AppResult<()> {
    if p.len() < password::MIN_LENGTH {
        return Err(AppError::BadRequest(format!(
            "password must be at least {} characters",
            password::MIN_LENGTH
        )));
    }
    Ok(())
}

async fn hash_password(p: &str) -> AppResult<String> {
    check_password(p)?;
    let pw = p.to_string();
    Ok(tokio::task::spawn_blocking(move || password::hash(&pw))
        .await
        .map_err(|e| AppError::Internal(e.into()))??)
}

pub async fn create_local(
    db: &SqlitePool,
    username: &str,
    password_plain: &str,
    profile: Profile,
    is_admin: bool,
) -> AppResult<i64> {
    let username = username.trim();
    if username.is_empty() || username.contains(char::is_whitespace) {
        return Err(AppError::BadRequest("username is required and cannot contain spaces".into()));
    }
    let phc = hash_password(password_plain).await?;
    let res = sqlx::query(
        "INSERT INTO users (username, password_hash, auth_provider, is_admin,
                            display_name, email, job_title, department, phone)
         VALUES (?, ?, 'local', ?, ?, ?, ?, ?, ?)",
    )
    .bind(username)
    .bind(phc)
    .bind(is_admin)
    .bind(clean(profile.display_name))
    .bind(clean(profile.email))
    .bind(clean(profile.job_title))
    .bind(clean(profile.department))
    .bind(clean(profile.phone))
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
            let profile = Profile { display_name: Some("Administrator".into()), ..Default::default() };
            create_local(db, u, p, profile, true)
                .await
                .map_err(|e| anyhow::anyhow!("creating bootstrap admin: {e}"))?;
            tracing::info!("created initial admin user '{u}'");
        }
        _ => tracing::warn!("no users exist; set ADMIN_USERNAME and ADMIN_PASSWORD to create one"),
    }
    Ok(())
}

fn require_admin(me: &User) -> AppResult<()> {
    if me.is_admin {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct GroupRef {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct UserDetail {
    #[serde(flatten)]
    pub user: User,
    pub groups: Vec<GroupRef>,
}

async fn detail(db: &SqlitePool, id: i64) -> AppResult<UserDetail> {
    let user = User::by_id(db, id).await?.ok_or(AppError::NotFound)?;
    let groups = sqlx::query_as(
        "SELECT g.id, g.name FROM groups g JOIN group_members m ON m.group_id = g.id
         WHERE m.user_id = ? ORDER BY g.name",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(UserDetail { user, groups })
}

async fn list(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Vec<User>>> {
    let users = sqlx::query_as(&format!("SELECT {USER_COLS} FROM users ORDER BY username"))
        .fetch_all(&state.db)
        .await?;
    Ok(Json(users))
}

async fn get_one(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<UserDetail>> {
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Deserialize)]
pub struct CreateUser {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(flatten)]
    pub profile: Profile,
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CreateUser>,
) -> AppResult<Json<UserDetail>> {
    require_admin(&me)?;
    let id = create_local(&state.db, &req.username, &req.password, req.profile, req.is_admin).await?;
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Deserialize)]
pub struct UpdateUser {
    #[serde(flatten)]
    pub profile: Profile,
    /// Admin only.
    pub is_admin: Option<bool>,
    /// Admin only.
    pub is_active: Option<bool>,
}

/// Users can edit their own profile; admins can edit anyone's and change
/// role / active status.
async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateUser>,
) -> AppResult<Json<UserDetail>> {
    if me.id != id {
        require_admin(&me)?;
    }
    if (req.is_admin.is_some() || req.is_active.is_some()) && !me.is_admin {
        return Err(AppError::Forbidden);
    }
    if me.id == id && (req.is_admin == Some(false) || req.is_active == Some(false)) {
        return Err(AppError::BadRequest("you can't remove your own admin role or disable yourself".into()));
    }
    let current = User::by_id(&state.db, id).await?.ok_or(AppError::NotFound)?;
    let p = req.profile;
    // Absent fields keep their value; empty strings clear them.
    let pick = |new: Option<String>, old: Option<String>| if new.is_some() { clean(new) } else { old };
    sqlx::query(
        "UPDATE users SET display_name = ?, email = ?, job_title = ?, department = ?, phone = ?,
                          is_admin = ?, is_active = ?
         WHERE id = ?",
    )
    .bind(pick(p.display_name, current.display_name))
    .bind(pick(p.email, current.email))
    .bind(pick(p.job_title, current.job_title))
    .bind(pick(p.department, current.department))
    .bind(pick(p.phone, current.phone))
    .bind(req.is_admin.unwrap_or(current.is_admin))
    .bind(req.is_active.unwrap_or(current.is_active))
    .bind(id)
    .execute(&state.db)
    .await?;
    if req.is_active == Some(false) {
        sqlx::query("DELETE FROM sessions WHERE user_id = ?").bind(id).execute(&state.db).await?;
    }
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Deserialize)]
pub struct ChangePassword {
    /// Required when changing your own password.
    pub current_password: Option<String>,
    pub new_password: String,
}

/// Admins can set anyone's password. Everyone else can change only their own,
/// and must give the current one. Other sessions of that user are signed out.
async fn set_password(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(req): Json<ChangePassword>,
) -> AppResult<StatusCode> {
    let row: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT auth_provider, password_hash FROM users WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (provider, phc) = row.ok_or(AppError::NotFound)?;
    if provider != "local" {
        return Err(AppError::BadRequest(format!("this user signs in with {provider}")));
    }
    if me.id == id {
        let current = req.current_password.clone().unwrap_or_default();
        let phc = phc.unwrap_or_default();
        let ok = tokio::task::spawn_blocking(move || password::verify(&current, &phc))
            .await
            .map_err(|e| AppError::Internal(e.into()))?;
        if !ok {
            return Err(AppError::BadRequest("current password is incorrect".into()));
        }
    } else {
        require_admin(&me)?;
    }
    let new_phc = hash_password(&req.new_password).await?;
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(new_phc)
        .bind(id)
        .execute(&state.db)
        .await?;
    let keep = jar.get(COOKIE_NAME).map(|c| c.value().to_string()).unwrap_or_default();
    sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token != ?")
        .bind(id)
        .bind(keep)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).patch(update))
        .route("/{id}/password", put(set_password))
}
