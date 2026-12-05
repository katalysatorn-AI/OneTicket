//! Contacts: people a ticket is about (the affected user / caller). They are
//! not users and cannot sign in. Any signed-in user can look up, add and edit
//! contacts, since resolvers usually create them while logging a call. Only
//! admins can delete one; doing so clears it from any tickets.

use axum::{
    extract::{Path, Query, State},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::require_admin,
    AppState,
};

#[derive(Serialize, sqlx::FromRow)]
pub struct Contact {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// How many tickets name this contact.
    pub ticket_count: i64,
    /// The user this contact belongs to: every user is also a contact, kept
    /// in step with the user's name and email (migration 0038).
    pub user_id: Option<i64>,
}

const SELECT: &str = "
    SELECT c.id, c.name, c.email, c.created_at, c.updated_at, c.user_id,
           (SELECT COUNT(*) FROM ticket_contacts tc WHERE tc.contact_id = c.id) AS ticket_count
    FROM contacts c";

async fn fetch(state: &AppState, id: i64) -> AppResult<Contact> {
    sqlx::query_as(&format!("{SELECT} WHERE c.id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)
}

/// Trims the name and email; an empty email becomes None.
fn clean(name: &str, email: Option<&str>) -> AppResult<(String, Option<String>)> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    let email = email.map(str::trim).filter(|e| !e.is_empty());
    if let Some(e) = email {
        if !valid_email(e) {
            return Err(AppError::BadRequest("that doesn't look like an email address".into()));
        }
    }
    Ok((name.to_string(), email.map(str::to_string)))
}

/// A light sanity check (something@something.tld, no spaces); not RFC 5322.
fn valid_email(e: &str) -> bool {
    match e.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.contains('@')
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !e.chars().any(char::is_whitespace)
        }
        None => false,
    }
}

fn map_unique(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => {
            AppError::Conflict("a contact with that email already exists".into())
        }
        other => other.into(),
    }
}

#[derive(Deserialize)]
pub struct ListQuery {
    /// Matches anywhere in the name or email, case-insensitively.
    pub q: Option<String>,
}

async fn list(
    State(state): State<AppState>,
    _u: CurrentUser,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<Contact>>> {
    let term = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let rows = match term {
        Some(t) => {
            let like = format!("%{}%", t.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            sqlx::query_as(&format!(
                "{SELECT} WHERE c.name LIKE ?1 ESCAPE '\\' OR c.email LIKE ?1 ESCAPE '\\'
                 ORDER BY c.name COLLATE NOCASE"
            ))
            .bind(like)
            .fetch_all(&state.db)
            .await?
        }
        None => sqlx::query_as(&format!("{SELECT} ORDER BY c.name COLLATE NOCASE")).fetch_all(&state.db).await?,
    };
    Ok(Json(rows))
}

async fn get_one(State(state): State<AppState>, _u: CurrentUser, Path(id): Path<i64>) -> AppResult<Json<Contact>> {
    Ok(Json(fetch(&state, id).await?))
}

#[derive(Deserialize)]
pub struct ContactInput {
    pub name: String,
    pub email: Option<String>,
}

async fn create(
    State(state): State<AppState>,
    _u: CurrentUser,
    Json(req): Json<ContactInput>,
) -> AppResult<Json<Contact>> {
    let (name, email) = clean(&req.name, req.email.as_deref())?;
    let res = sqlx::query("INSERT INTO contacts (name, email) VALUES (?, ?)")
        .bind(name)
        .bind(email)
        .execute(&state.db)
        .await
        .map_err(map_unique)?;
    Ok(Json(fetch(&state, res.last_insert_rowid()).await?))
}

async fn update(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<ContactInput>,
) -> AppResult<Json<Contact>> {
    let (name, email) = clean(&req.name, req.email.as_deref())?;
    ensure_not_user(&state, id).await?;
    let res = sqlx::query(
        "UPDATE contacts SET name = ?, email = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
    )
    .bind(name)
    .bind(email)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(map_unique)?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(fetch(&state, id).await?))
}

async fn delete(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<()> {
    require_admin(&me)?;
    ensure_not_user(&state, id).await?;
    let res = sqlx::query("DELETE FROM contacts WHERE id = ?").bind(id).execute(&state.db).await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

/// A user's own contact follows the user: change the user instead.
async fn ensure_not_user(state: &AppState, id: i64) -> AppResult<()> {
    let user: Option<Option<i64>> =
        sqlx::query_scalar("SELECT user_id FROM contacts WHERE id = ?").bind(id).fetch_optional(&state.db).await?;
    if matches!(user, Some(Some(_))) {
        return Err(AppError::Conflict("this contact belongs to a user; change the user instead".into()));
    }
    Ok(())
}

/// The contact of user `user_id` (every user has one; made if missing).
pub async fn of_user(db: &sqlx::SqlitePool, user_id: i64) -> AppResult<i64> {
    if let Some(id) = sqlx::query_scalar("SELECT id FROM contacts WHERE user_id = ?").bind(user_id).fetch_optional(db).await? {
        return Ok(id);
    }
    Ok(sqlx::query(
        "INSERT INTO contacts (name, user_id) SELECT COALESCE(NULLIF(display_name, ''), username), id FROM users WHERE id = ?",
    )
    .bind(user_id)
    .execute(db)
    .await?
    .last_insert_rowid())
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(list).post(create)).route("/{id}", get(get_one).put(update).delete(delete))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_emails() {
        assert!(valid_email("sam@example.com"));
        assert!(valid_email("first.last+tag@sub.example.co.uk"));
        assert!(!valid_email("sam"));
        assert!(!valid_email("@example.com"));
        assert!(!valid_email("sam@example"));
        assert!(!valid_email("sam@.com"));
        assert!(!valid_email("sam@@example.com"));
        assert!(!valid_email("sam smith@example.com"));
    }

    #[test]
    fn cleans_input() {
        assert_eq!(clean("  Sam ", Some("  ")).unwrap(), ("Sam".into(), None));
        assert_eq!(clean("Sam", Some(" s@x.io ")).unwrap(), ("Sam".into(), Some("s@x.io".into())));
        assert!(clean("  ", None).is_err());
        assert!(clean("Sam", Some("nope")).is_err());
    }
}
