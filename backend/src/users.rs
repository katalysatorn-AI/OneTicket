use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
    Json, Router,
};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, SqlitePool, Transaction};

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
    /// Can sign in with a local password.
    pub has_password: bool,
    /// Member of at least one group that grants admin.
    pub is_admin: bool,
    pub is_active: bool,
    pub created_at: String,
    /// Name of the identity provider that manages this user's profile, if any.
    pub managed_by: Option<String>,
    /// The provider sets `display_name`; it can't be edited in OneTicket.
    pub managed_name: bool,
    /// The provider sets `email`; it can't be edited in OneTicket.
    pub managed_email: bool,
    /// The user set their current email themselves, so SSO won't adopt this
    /// account by it until an admin confirms it.
    pub email_self_set: bool,
    /// A service account (tokens.rs): can't sign in; only its API tokens
    /// act as it.
    pub is_service: bool,
    /// May make personal API tokens: an admin, or in a group that grants it.
    pub can_create_tokens: bool,
}

/// Select users as alias `u`; append WHERE / JOIN / ORDER BY as needed.
/// The system user (see `system_user_id`) is never included, so it can't be
/// listed, looked up, edited, picked or added to groups through the API.
pub const USER_SELECT: &str = "SELECT u.id, u.username, u.display_name, u.email, u.job_title,
    u.department, u.phone, (u.password_hash IS NOT NULL) AS has_password,
    EXISTS (SELECT 1 FROM group_members am JOIN groups ag ON ag.id = am.group_id
            WHERE am.user_id = u.id AND ag.grants_admin = 1) AS is_admin,
    u.is_active, u.created_at,
    (SELECT p.name FROM oidc_providers p WHERE p.id = u.managed_by) AS managed_by,
    (u.managed_by IS NOT NULL AND u.managed_name) AS managed_name,
    (u.managed_by IS NOT NULL AND u.managed_email) AS managed_email,
    u.email_self_set, u.is_service,
    EXISTS (SELECT 1 FROM group_members tm JOIN groups tg ON tg.id = tm.group_id
            WHERE tm.user_id = u.id AND (tg.grants_admin = 1 OR tg.grants_tokens = 1)) AS can_create_tokens
    FROM (SELECT * FROM users WHERE is_system = 0) u";

/// SQL for the id of the built-in system user (migration 0025): the author
/// of tickets that OneTicket opens by itself, e.g. from webhooks and URL
/// checks. Hidden everywhere and can't sign in.
pub const SYSTEM_USER_SQL: &str = "SELECT id FROM users WHERE is_system = 1 ORDER BY id LIMIT 1";

impl User {
    pub async fn by_id<'e, E: sqlx::SqliteExecutor<'e>>(db: E, id: i64) -> sqlx::Result<Option<User>> {
        sqlx::query_as(&format!("{USER_SELECT} WHERE u.id = ?")).bind(id).fetch_optional(db).await
    }

    /// The system user (SYSTEM_USER_SQL), for what OneTicket does through
    /// code that acts as a user, e.g. opening a ticket from an email.
    pub async fn system<'e, E: sqlx::SqliteExecutor<'e>>(db: E) -> sqlx::Result<User> {
        let select = USER_SELECT.replace("WHERE is_system = 0", "WHERE is_system = 1");
        sqlx::query_as(&format!("{select} ORDER BY u.id LIMIT 1")).fetch_one(db).await
    }
}

pub fn require_admin(me: &User) -> AppResult<()> {
    if me.is_admin {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

/// Call inside a transaction after any change that could remove admin rights
/// (deleting/disabling users, changing admin group membership). Fails if no
/// active admin would be left, so the caller's transaction is rolled back.
pub async fn ensure_admin_remains(tx: &mut Transaction<'_, Sqlite>) -> AppResult<()> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT u.id) FROM users u
         JOIN group_members m ON m.user_id = u.id JOIN groups g ON g.id = m.group_id
         WHERE g.grants_admin = 1 AND u.is_active = 1 AND NOT u.is_service",
    )
    .fetch_one(&mut **tx)
    .await?;
    if n == 0 {
        return Err(AppError::BadRequest("that would leave OneTicket with no active administrator".into()));
    }
    Ok(())
}

pub async fn admin_group_id<'e, E: sqlx::SqliteExecutor<'e>>(db: E) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT id FROM groups WHERE is_system = 1 AND grants_admin = 1 ORDER BY id LIMIT 1")
        .fetch_one(db)
        .await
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

pub fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Fails with Conflict if another user already has this email (emails are
/// unique, case-insensitive). `except` is the user being edited.
pub async fn ensure_email_free<'e, E: sqlx::SqliteExecutor<'e>>(
    db: E,
    email: Option<&str>,
    except: Option<i64>,
) -> AppResult<()> {
    let Some(email) = email else { return Ok(()) };
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE email = ? COLLATE NOCASE AND id IS NOT ?)")
            .bind(email)
            .bind(except)
            .fetch_one(db)
            .await?;
    if taken {
        return Err(AppError::Conflict(format!("another user already has the email '{email}'")));
    }
    Ok(())
}

/// Whether users may change their own email (Settings → Users).
pub async fn users_can_change_email<'e, E: sqlx::SqliteExecutor<'e>>(db: E) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT users_can_change_email FROM account_settings WHERE id = 1").fetch_one(db).await
}

async fn hash_password(p: &str) -> AppResult<String> {
    if p.len() < password::MIN_LENGTH {
        return Err(AppError::BadRequest(format!("password must be at least {} characters", password::MIN_LENGTH)));
    }
    let pw = p.to_string();
    Ok(tokio::task::spawn_blocking(move || password::hash(&pw)).await.map_err(|e| AppError::Internal(e.into()))??)
}

/// Insert a user. `password_plain` None creates an SSO-only user.
pub async fn insert_user(
    db: &SqlitePool,
    username: &str,
    password_plain: Option<&str>,
    profile: Profile,
    origin: &str,
) -> AppResult<i64> {
    let username = username.trim();
    if username.is_empty() || username.contains(char::is_whitespace) {
        return Err(AppError::BadRequest("username is required and cannot contain spaces".into()));
    }
    let email = clean(profile.email);
    ensure_email_free(db, email.as_deref(), None).await?;
    let phc = match password_plain {
        Some(p) => Some(hash_password(p).await?),
        None => None,
    };
    let res = sqlx::query(
        "INSERT INTO users (username, password_hash, auth_provider,
                            display_name, email, job_title, department, phone)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(username)
    .bind(phc)
    .bind(origin)
    .bind(clean(profile.display_name))
    .bind(email)
    .bind(clean(profile.job_title))
    .bind(clean(profile.department))
    .bind(clean(profile.phone))
    .execute(db)
    .await;
    match res {
        Ok(r) => Ok(r.last_insert_rowid()),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(unique_conflict(e.message(), username)),
        Err(e) => Err(e.into()),
    }
}

/// Turn a unique-constraint failure on users into a readable Conflict.
fn unique_conflict(message: &str, username: &str) -> AppError {
    if message.contains("users.email") {
        AppError::Conflict("another user already has that email".into())
    } else {
        AppError::Conflict(format!("username '{username}' is taken"))
    }
}

/// On first start with an empty users table, create an admin from
/// ADMIN_USERNAME / ADMIN_PASSWORD and put them in Administrators.
pub async fn bootstrap_admin(db: &SqlitePool, config: &Config) -> anyhow::Result<()> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE is_system = 0").fetch_one(db).await?;
    if count > 0 {
        return Ok(());
    }
    match (&config.admin_username, &config.admin_password) {
        (Some(u), Some(p)) => {
            let profile = Profile { display_name: Some("Administrator".into()), ..Default::default() };
            let id = insert_user(db, u, Some(p), profile, "local")
                .await
                .map_err(|e| anyhow::anyhow!("creating bootstrap admin: {e}"))?;
            sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES (?, ?)")
                .bind(admin_group_id(db).await?)
                .bind(id)
                .execute(db)
                .await?;
            tracing::info!("created initial admin user '{u}'");
        }
        _ => tracing::warn!("no users exist; set ADMIN_USERNAME and ADMIN_PASSWORD to create one"),
    }
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct GroupRef {
    pub id: i64,
    pub name: String,
    pub grants_admin: bool,
    pub source: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Identity {
    pub id: i64,
    pub provider_id: i64,
    pub provider_name: String,
    pub subject: String,
    pub linked_at: String,
    pub last_login: Option<String>,
}

#[derive(Serialize)]
pub struct UserDetail {
    #[serde(flatten)]
    pub user: User,
    pub groups: Vec<GroupRef>,
    pub identities: Vec<Identity>,
}

async fn detail(db: &SqlitePool, id: i64) -> AppResult<UserDetail> {
    let user = User::by_id(db, id).await?.ok_or(AppError::NotFound)?;
    let groups = sqlx::query_as(
        "SELECT g.id, g.name, g.grants_admin, m.source FROM groups g
         JOIN group_members m ON m.group_id = g.id WHERE m.user_id = ? ORDER BY g.name",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let identities = sqlx::query_as(
        "SELECT i.id, i.provider_id, p.name AS provider_name, i.subject, i.linked_at, i.last_login
         FROM user_identities i JOIN oidc_providers p ON p.id = i.provider_id
         WHERE i.user_id = ? ORDER BY p.name",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(UserDetail { user, groups, identities })
}

/// What everyone signed in may see of a user: the directory fields. How
/// they sign in and how SSO manages them is for admins (and themselves,
/// through `/api/auth/me`).
#[derive(Serialize)]
pub struct PublicUser {
    pub id: i64,
    pub username: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub job_title: Option<String>,
    pub department: Option<String>,
    pub phone: Option<String>,
    pub is_admin: bool,
    pub is_active: bool,
}

impl From<User> for PublicUser {
    fn from(u: User) -> Self {
        PublicUser {
            id: u.id,
            username: u.username,
            display_name: u.display_name,
            email: u.email,
            job_title: u.job_title,
            department: u.department,
            phone: u.phone,
            is_admin: u.is_admin,
            is_active: u.is_active,
        }
    }
}

/// A user as `viewer` may see them: everything for admins, else `PublicUser`.
#[derive(Serialize)]
#[serde(untagged)]
pub enum UserView {
    Full(User),
    Public(PublicUser),
}

impl User {
    pub fn view_for(self, viewer: &User) -> UserView {
        if viewer.is_admin {
            UserView::Full(self)
        } else {
            UserView::Public(self.into())
        }
    }
}

async fn list(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<UserView>>> {
    let users: Vec<User> = sqlx::query_as(&format!("{USER_SELECT} ORDER BY u.username")).fetch_all(&state.db).await?;
    Ok(Json(users.into_iter().map(|u| u.view_for(&me)).collect()))
}

/// GET /api/users/{id}: admins also get sign-in details and linked SSO
/// identities.
async fn get_one(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<serde_json::Value>> {
    let d = detail(&state.db, id).await?;
    let v = if me.is_admin {
        serde_json::to_value(d)
    } else {
        #[derive(Serialize)]
        struct Public {
            #[serde(flatten)]
            user: PublicUser,
            groups: Vec<GroupRef>,
        }
        serde_json::to_value(Public { user: d.user.into(), groups: d.groups })
    };
    Ok(Json(v.map_err(anyhow::Error::from)?))
}

#[derive(Deserialize)]
pub struct CreateUser {
    pub username: String,
    /// Omit for an SSO-only user.
    pub password: Option<String>,
    #[serde(default)]
    pub group_ids: Vec<i64>,
    #[serde(flatten)]
    pub profile: Profile,
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CreateUser>,
) -> AppResult<Json<UserDetail>> {
    require_admin(&me)?;
    let pw = req.password.as_deref().filter(|p| !p.is_empty());
    let id = insert_user(&state.db, &req.username, pw, req.profile, "local").await?;
    for gid in req.group_ids {
        sqlx::query("INSERT OR IGNORE INTO group_members (group_id, user_id) SELECT id, ? FROM groups WHERE id = ?")
            .bind(id)
            .bind(gid)
            .execute(&state.db)
            .await?;
    }
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Deserialize)]
pub struct UpdateUser {
    #[serde(flatten)]
    pub profile: Profile,
    /// Admin only.
    pub is_active: Option<bool>,
    /// Admin only: trust the user's current email for SSO adoption.
    #[serde(default)]
    pub confirm_email: bool,
}

/// Users can edit their own profile; admins can edit anyone's and
/// enable/disable accounts. Admin rights are managed through groups.
///
/// Email is admin-only unless the "users can change their email" setting is
/// on; an email a user sets themselves is marked `email_self_set` and never
/// used for SSO adoption. Fields managed by an identity provider can't be
/// changed by anyone.
async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateUser>,
) -> AppResult<Json<UserDetail>> {
    if me.id != id || req.is_active.is_some() || req.confirm_email {
        require_admin(&me)?;
    }
    if me.id == id && req.is_active == Some(false) {
        return Err(AppError::BadRequest("you can't disable your own account".into()));
    }
    let current = User::by_id(&state.db, id).await?.ok_or(AppError::NotFound)?;
    let p = req.profile;
    // Absent fields keep their value; empty strings clear them.
    let pick = |new: Option<String>, old: &Option<String>| if new.is_some() { clean(new) } else { old.clone() };
    let display_name = pick(p.display_name, &current.display_name);
    let email = pick(p.email, &current.email);
    let provider = current.managed_by.as_deref().unwrap_or("the identity provider");
    if current.managed_name && display_name != current.display_name {
        return Err(AppError::BadRequest(format!("the name is managed by {provider} and can't be changed here")));
    }
    let email_changed = email.as_deref().map(str::to_lowercase) != current.email.as_deref().map(str::to_lowercase);
    // Who set the email decides whether SSO may adopt this account by it.
    let mut email_self_set = None;
    if email_changed {
        if current.managed_email {
            return Err(AppError::BadRequest(format!("the email is managed by {provider} and can't be changed here")));
        }
        if me.is_admin {
            email_self_set = Some(false);
        } else if users_can_change_email(&state.db).await? {
            email_self_set = Some(true);
        } else {
            return Err(AppError::BadRequest("only an administrator can change your email".into()));
        }
        ensure_email_free(&state.db, email.as_deref(), Some(id)).await?;
    } else if req.confirm_email {
        email_self_set = Some(false);
    }
    let mut tx = state.db.begin().await?;
    let res = sqlx::query(
        "UPDATE users SET display_name = ?, email = ?, email_self_set = COALESCE(?, email_self_set),
                          job_title = ?, department = ?, phone = ?, is_active = ?
         WHERE id = ?",
    )
    .bind(display_name)
    .bind(email)
    .bind(email_self_set)
    .bind(pick(p.job_title, &current.job_title))
    .bind(pick(p.department, &current.department))
    .bind(pick(p.phone, &current.phone))
    .bind(req.is_active.unwrap_or(current.is_active))
    .bind(id)
    .execute(&mut *tx)
    .await;
    if let Err(sqlx::Error::Database(e)) = &res {
        if e.is_unique_violation() {
            return Err(unique_conflict(e.message(), &current.username));
        }
    }
    res?;
    if req.is_active == Some(false) {
        ensure_admin_remains(&mut tx).await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = ?").bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(Json(detail(&state.db, id).await?))
}

/// Permanently delete a user. Their tickets stay; creator/assignee become empty.
async fn delete(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    require_admin(&me)?;
    if me.id == id {
        return Err(AppError::BadRequest("you can't delete your own account".into()));
    }
    let mut tx = state.db.begin().await?;
    let r = sqlx::query("DELETE FROM users WHERE id = ? AND is_system = 0").bind(id).execute(&mut *tx).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    ensure_admin_remains(&mut tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ChangePassword {
    /// Required when changing your own existing password.
    pub current_password: Option<String>,
    pub new_password: String,
}

/// Admins can set anyone's password (this also gives SSO users a local
/// login). Users can change their own, giving the current one if they have
/// one. Other sessions of that user are signed out.
async fn set_password(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(req): Json<ChangePassword>,
) -> AppResult<StatusCode> {
    let phc: Option<Option<String>> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ? AND is_system = 0 AND is_service = 0")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let phc = phc.ok_or(AppError::NotFound)?;
    if me.id == id {
        if let Some(phc) = phc {
            let current = req.current_password.clone().unwrap_or_default();
            let ok = tokio::task::spawn_blocking(move || password::verify(&current, &phc))
                .await
                .map_err(|e| AppError::Internal(e.into()))?;
            if !ok {
                return Err(AppError::BadRequest("current password is incorrect".into()));
            }
        }
    } else {
        require_admin(&me)?;
    }
    let new_phc = hash_password(&req.new_password).await?;
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?").bind(new_phc).bind(id).execute(&state.db).await?;
    let keep = jar.get(COOKIE_NAME).map(|c| crate::auth::session::token_hash(c.value())).unwrap_or_default();
    sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token != ?").bind(id).bind(keep).execute(&state.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Remove a user's local password so they can only use SSO. Admin only, and
/// only if they have a linked identity to sign in with.
async fn clear_password(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    require_admin(&me)?;
    let linked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_identities WHERE user_id = ?")
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    if linked == 0 {
        return Err(AppError::BadRequest("this user has no SSO identity, so they'd be locked out".into()));
    }
    sqlx::query("UPDATE users SET password_hash = NULL WHERE id = ?").bind(id).execute(&state.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Unlink an SSO identity. Admin only.
async fn unlink_identity(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, identity_id)): Path<(i64, i64)>,
) -> AppResult<Json<UserDetail>> {
    require_admin(&me)?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM user_identities WHERE id = ? AND user_id = ?")
        .bind(identity_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // A provider the user is no longer linked to stops managing their profile.
    sqlx::query(
        "UPDATE users SET managed_by = NULL, managed_name = 0, managed_email = 0
         WHERE id = ? AND managed_by IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM user_identities i WHERE i.user_id = users.id AND i.provider_id = users.managed_by)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Serialize, Deserialize, sqlx::FromRow)]
pub struct AccountSettings {
    pub users_can_change_email: bool,
}

/// Any signed-in user can read the account settings (the profile page needs
/// them); only admins can change them.
async fn get_account_settings(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<AccountSettings>> {
    Ok(Json(AccountSettings { users_can_change_email: users_can_change_email(&state.db).await? }))
}

async fn put_account_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<AccountSettings>,
) -> AppResult<Json<AccountSettings>> {
    require_admin(&me)?;
    sqlx::query(
        "UPDATE account_settings SET users_can_change_email = ?,
                updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = 1",
    )
    .bind(req.users_can_change_email)
    .execute(&state.db)
    .await?;
    Ok(Json(req))
}

pub fn settings_router() -> Router<AppState> {
    Router::new().route("/", get(get_account_settings).put(put_account_settings))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).patch(update).delete(delete))
        .route("/{id}/password", put(set_password).delete(clear_password))
        .route("/{id}/identities/{identity_id}", axum::routing::delete(unlink_identity))
}

#[cfg(test)]
mod system_user_tests {
    use super::*;

    #[tokio::test]
    async fn the_system_user_is_hidden_and_doesnt_count() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let system: i64 = sqlx::query_scalar(SYSTEM_USER_SQL).fetch_one(&db).await.unwrap();
        // Not listed, and can't be looked up.
        let all: Vec<User> = sqlx::query_as(USER_SELECT).fetch_all(&db).await.unwrap();
        assert!(all.is_empty());
        assert!(User::by_id(&db, system).await.unwrap().is_none());
        // A fresh install still creates its first admin.
        let config = Config {
            admin_username: Some("admin".into()),
            admin_password: Some("a-long-enough-password".into()),
            ..Config::for_tests()
        };
        bootstrap_admin(&db, &config).await.unwrap();
        let all: Vec<User> = sqlx::query_as(USER_SELECT).fetch_all(&db).await.unwrap();
        assert_eq!(all.iter().map(|u| (u.username.as_str(), u.is_admin)).collect::<Vec<_>>(), vec![("admin", true)]);
    }
}
