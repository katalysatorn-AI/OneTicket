//! API tokens, for scripts and integrations: `Authorization: Bearer ot_…`
//! on any staff API endpoint acts as the token's user, without a session.
//!
//! - **Personal** tokens act as the user who made them, with their rights.
//! - **Service** tokens act as a *service account*: a user, made by an
//!   admin, that can't sign in (no password, no SSO). Its groups decide what
//!   it may do.
//!
//! Personal tokens can be made by admins and by members of a group with
//! `grants_tokens` ("Members can create API tokens"). Taking that away
//! doesn't revoke tokens already made: admins revoke them.
//!
//! Every token has an expiry. Its owner can revoke it, and admins can see
//! and revoke every token. Tokens are stored as SHA-256 hashes and shown
//! once, when made. A token can't make other tokens, and the service portal
//! ignores tokens.

use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::{delete, get},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        session::{random_token, token_hash},
        CurrentUser,
    },
    error::{AppError, AppResult},
    users::{require_admin, User},
    AppState,
};

/// What every token starts with, so they're easy to recognise (and to find
/// if one leaks).
pub const PREFIX: &str = "ot_";
/// Longest allowed lifetime.
pub const MAX_DAYS: i64 = 730;

/// The bearer token in `Authorization`, if any.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let v = headers.get(axum::http::header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = v.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim()).filter(|t| !t.is_empty())
}

/// The user a valid token acts as: not revoked or expired, and the user
/// active. Notes when it was last used (at most once a minute).
pub async fn authenticate(db: &sqlx::SqlitePool, token: &str) -> AppResult<i64> {
    if !token.starts_with(PREFIX) {
        return Err(AppError::Unauthorized);
    }
    let hash = token_hash(token);
    let found: Option<(i64, i64)> = sqlx::query_as(
        "SELECT t.id, t.user_id FROM api_tokens t JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = ? AND t.revoked_at IS NULL
           AND t.expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now') AND u.is_active AND NOT u.is_system",
    )
    .bind(&hash)
    .fetch_optional(db)
    .await?;
    let (id, user) = found.ok_or(AppError::Unauthorized)?;
    sqlx::query(
        "UPDATE api_tokens SET last_used_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ? AND (last_used_at IS NULL OR last_used_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 minute'))",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(user)
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Token {
    pub id: i64,
    pub name: String,
    /// The first characters, e.g. "ot_3kF9a…", to recognise it.
    pub prefix: String,
    pub user_id: i64,
    /// Who it acts as.
    pub user: String,
    /// Acts as a service account.
    pub service: bool,
    pub created_by: Option<String>,
    pub created_at: String,
    pub expires_at: String,
    pub last_used_at: Option<String>,
    pub revoked_at: Option<String>,
    pub revoked_by: Option<String>,
    /// Neither revoked nor expired.
    pub active: bool,
}

const SELECT: &str = "SELECT t.id, t.name, t.prefix, t.user_id,
       COALESCE(NULLIF(u.display_name, ''), u.username) AS user, u.is_service AS service,
       (SELECT username FROM users WHERE id = t.created_by) AS created_by,
       t.created_at, t.expires_at, t.last_used_at, t.revoked_at,
       (SELECT username FROM users WHERE id = t.revoked_by) AS revoked_by,
       (t.revoked_at IS NULL AND t.expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')) AS active
    FROM api_tokens t JOIN users u ON u.id = t.user_id";

#[derive(Deserialize)]
pub struct ListQuery {
    /// Admins: every token, not only their own.
    #[serde(default)]
    pub all: bool,
}

/// GET /api/tokens: your personal tokens (admins: `?all=true` for every
/// token, service tokens included). Newest first.
async fn list(State(state): State<AppState>, CurrentUser(me): CurrentUser, Query(q): Query<ListQuery>) -> AppResult<Json<Vec<Token>>> {
    let rows = if q.all {
        require_admin(&me)?;
        sqlx::query_as(&format!("{SELECT} ORDER BY t.id DESC")).fetch_all(&state.db).await?
    } else {
        sqlx::query_as(&format!("{SELECT} WHERE t.user_id = ? ORDER BY t.id DESC")).bind(me.id).fetch_all(&state.db).await?
    };
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct NewToken {
    pub name: String,
    /// 1 to 730 days.
    pub expires_in_days: i64,
    /// Admins: a service account to make it for; left out, a personal token.
    pub service_account_id: Option<i64>,
}

#[derive(Serialize)]
pub struct Created {
    /// The token itself: shown this once, never again.
    pub token: String,
    #[serde(flatten)]
    pub info: Token,
}

/// POST /api/tokens. Only with a signed-in session, not with a token.
async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    headers: HeaderMap,
    Json(req): Json<NewToken>,
) -> AppResult<Json<Created>> {
    if bearer(&headers).is_some() {
        return Err(AppError::Forbidden);
    }
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::BadRequest("a token needs a name (100 characters at most)".into()));
    }
    if !(1..=MAX_DAYS).contains(&req.expires_in_days) {
        return Err(AppError::BadRequest(format!("expires_in_days must be 1 to {MAX_DAYS}")));
    }
    let owner = match req.service_account_id {
        None if !me.can_create_tokens => {
            return Err(AppError::BadRequest(
                "you may not make API tokens: ask an administrator to add you to a group that allows it".into(),
            ))
        }
        None => me.id,
        Some(id) => {
            require_admin(&me)?;
            let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = ? AND is_service AND is_active)")
                .bind(id)
                .fetch_one(&state.db)
                .await?;
            if !ok {
                return Err(AppError::BadRequest("no such active service account".into()));
            }
            id
        }
    };
    let token = format!("{PREFIX}{}", random_token(32));
    let prefix: String = token.chars().take(PREFIX.len() + 6).collect();
    let id = sqlx::query(
        "INSERT INTO api_tokens (user_id, name, token_hash, prefix, created_by, expires_at)
         VALUES (?, ?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?))",
    )
    .bind(owner)
    .bind(name)
    .bind(token_hash(&token))
    .bind(&prefix)
    .bind(me.id)
    .bind(format!("+{} days", req.expires_in_days))
    .execute(&state.db)
    .await?
    .last_insert_rowid();
    let info = sqlx::query_as(&format!("{SELECT} WHERE t.id = ?")).bind(id).fetch_one(&state.db).await?;
    tracing::info!("{} made API token {prefix}… \"{name}\"", me.username);
    Ok(Json(Created { token, info }))
}

/// DELETE /api/tokens/{id}: revoke. Your own personal tokens; admins any.
async fn revoke(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<Json<Token>> {
    let owner: Option<i64> =
        sqlx::query_scalar("SELECT user_id FROM api_tokens WHERE id = ?").bind(id).fetch_optional(&state.db).await?;
    let owner = owner.ok_or(AppError::NotFound)?;
    if owner != me.id && !me.is_admin {
        return Err(AppError::NotFound);
    }
    sqlx::query(
        "UPDATE api_tokens SET revoked_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), revoked_by = ?
         WHERE id = ? AND revoked_at IS NULL",
    )
    .bind(me.id)
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(Json(sqlx::query_as(&format!("{SELECT} WHERE t.id = ?")).bind(id).fetch_one(&state.db).await?))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct ServiceAccount {
    pub id: i64,
    pub username: String,
    pub display_name: Option<String>,
    pub is_active: bool,
    pub created_at: String,
    /// Names of its groups.
    pub groups: String,
    pub active_tokens: i64,
}

/// GET /api/service-accounts (admin)
async fn accounts(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<ServiceAccount>>> {
    require_admin(&me)?;
    Ok(Json(
        sqlx::query_as(
            "SELECT u.id, u.username, u.display_name, u.is_active, u.created_at,
                    COALESCE((SELECT group_concat(g.name, ', ') FROM group_members m JOIN groups g ON g.id = m.group_id
                              WHERE m.user_id = u.id), '') AS groups,
                    (SELECT COUNT(*) FROM api_tokens t WHERE t.user_id = u.id AND t.revoked_at IS NULL
                       AND t.expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')) AS active_tokens
             FROM users u WHERE u.is_service AND NOT u.is_system ORDER BY u.username COLLATE NOCASE",
        )
        .fetch_all(&state.db)
        .await?,
    ))
}

#[derive(Deserialize)]
pub struct NewAccount {
    pub username: String,
    pub display_name: Option<String>,
}

/// POST /api/service-accounts (admin): a user that can't sign in. Give it
/// groups on the Groups page, then tokens.
async fn create_account(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    headers: HeaderMap,
    Json(req): Json<NewAccount>,
) -> AppResult<Json<User>> {
    require_admin(&me)?;
    if bearer(&headers).is_some() {
        return Err(AppError::Forbidden);
    }
    let username = req.username.trim();
    let valid = !username.is_empty()
        && username.len() <= 64
        && username.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !valid {
        return Err(AppError::BadRequest("username: letters, digits, '.', '_' and '-' (64 at most)".into()));
    }
    let display = req.display_name.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let id = sqlx::query("INSERT INTO users (username, display_name, is_service) VALUES (?, ?, 1)")
        .bind(username)
        .bind(display)
        .execute(&state.db)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(d) if d.is_unique_violation() => AppError::Conflict("that username is taken".into()),
            e => e.into(),
        })?
        .last_insert_rowid();
    Ok(Json(User::by_id(&state.db, id).await?.ok_or(AppError::NotFound)?))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(list).post(create)).route("/{id}", delete(revoke))
}

pub fn accounts_router() -> Router<AppState> {
    Router::new().route("/", get(accounts).post(create_account))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn db() -> sqlx::SqlitePool {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        db
    }

    async fn token(db: &sqlx::SqlitePool, user: i64, expires: &str) -> String {
        let t = format!("{PREFIX}{}", random_token(32));
        sqlx::query("INSERT INTO api_tokens (user_id, name, token_hash, prefix, expires_at) VALUES (?, 'x', ?, 'ot_', ?)")
            .bind(user)
            .bind(token_hash(&t))
            .bind(expires)
            .execute(db)
            .await
            .unwrap();
        t
    }

    #[test]
    fn reads_bearer_tokens() {
        let mut h = HeaderMap::new();
        assert_eq!(bearer(&h), None);
        h.insert("authorization", "Bearer ot_abc".parse().unwrap());
        assert_eq!(bearer(&h), Some("ot_abc"));
        h.insert("authorization", "bearer  ot_abc ".parse().unwrap());
        assert_eq!(bearer(&h), Some("ot_abc"));
        h.insert("authorization", "Basic xyz".parse().unwrap());
        assert_eq!(bearer(&h), None);
    }

    #[tokio::test]
    async fn only_live_tokens_of_active_users_work() {
        let db = db().await;
        let sam = sqlx::query("INSERT INTO users (username) VALUES ('sam')").execute(&db).await.unwrap().last_insert_rowid();
        let good = token(&db, sam, "2999-01-01T00:00:00Z").await;
        let old = token(&db, sam, "2000-01-01T00:00:00Z").await;
        assert_eq!(authenticate(&db, &good).await.unwrap(), sam);
        assert!(authenticate(&db, &old).await.is_err());
        assert!(authenticate(&db, "ot_not-a-token").await.is_err());
        assert!(authenticate(&db, "something-else").await.is_err());
        // Last use is noted.
        let used: Option<String> = sqlx::query_scalar("SELECT last_used_at FROM api_tokens WHERE expires_at LIKE '2999%'")
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(used.is_some());
        // Revoked, or the user deactivated: no longer.
        sqlx::query("UPDATE users SET is_active = 0 WHERE id = ?").bind(sam).execute(&db).await.unwrap();
        assert!(authenticate(&db, &good).await.is_err());
        sqlx::query("UPDATE users SET is_active = 1 WHERE id = ?").bind(sam).execute(&db).await.unwrap();
        sqlx::query("UPDATE api_tokens SET revoked_at = 'x'").execute(&db).await.unwrap();
        assert!(authenticate(&db, &good).await.is_err());
    }

    #[tokio::test]
    async fn only_admins_and_token_groups_may_make_tokens() {
        let db = db().await;
        let sam = sqlx::query("INSERT INTO users (username) VALUES ('sam')").execute(&db).await.unwrap().last_insert_rowid();
        let can = || {
            let db = db.clone();
            async move { User::by_id(&db, sam).await.unwrap().unwrap().can_create_tokens }
        };
        assert!(!can().await);
        let g = sqlx::query("INSERT INTO groups (name, grants_tokens) VALUES ('Scripters', 1)").execute(&db).await.unwrap().last_insert_rowid();
        sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES (?, ?)").bind(g).bind(sam).execute(&db).await.unwrap();
        assert!(can().await);
        sqlx::query("UPDATE groups SET grants_tokens = 0, grants_admin = 1 WHERE id = ?").bind(g).execute(&db).await.unwrap();
        assert!(can().await);
        sqlx::query("UPDATE groups SET grants_admin = 0 WHERE id = ?").bind(g).execute(&db).await.unwrap();
        assert!(!can().await);
    }

    #[tokio::test]
    async fn service_accounts_are_not_contacts() {
        let db = db().await;
        sqlx::query("INSERT INTO users (username, is_service) VALUES ('ci-bot', 1)").execute(&db).await.unwrap();
        let contacts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contacts WHERE user_id IS NOT NULL").fetch_one(&db).await.unwrap();
        assert_eq!(contacts, 0);
    }
}
