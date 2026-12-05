//! Canned responses: saved note texts that resolvers insert into notes
//! (migration 0043). Placeholders such as `{contact}` and `{ticket}` are
//! filled in by the browser when inserting (frontend `canned.js`), so the
//! text stays editable before it's posted.
//!
//! Personal responses belong to whoever made them. Shared ones are for
//! everyone, and only admins make, change or delete them.

use axum::{
    extract::{Path, State},
    routing::{get, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::{require_admin, User},
    AppState,
};

#[derive(Serialize, sqlx::FromRow)]
pub struct Canned {
    pub id: i64,
    pub name: String,
    pub body: String,
    pub shared: bool,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub struct Input {
    pub name: String,
    pub body: String,
    #[serde(default)]
    pub shared: bool,
}

const SELECT: &str = "SELECT id, name, body, owner_id IS NULL AS shared, updated_at FROM canned_responses";

fn check(input: &Input) -> AppResult<(String, String)> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::BadRequest("the name must be 1 to 100 characters".into()));
    }
    if input.body.trim().is_empty() || input.body.chars().count() > 20000 {
        return Err(AppError::BadRequest("the text must be 1 to 20000 characters".into()));
    }
    Ok((name.to_string(), input.body.clone()))
}

/// Who may change a response: its owner, or an admin for a shared one.
async fn may_change(db: &sqlx::SqlitePool, me: &User, id: i64) -> AppResult<()> {
    let owner: Option<Option<i64>> =
        sqlx::query_scalar("SELECT owner_id FROM canned_responses WHERE id = ?").bind(id).fetch_optional(db).await?;
    match owner.ok_or(AppError::NotFound)? {
        Some(o) if o == me.id => Ok(()),
        Some(_) => Err(AppError::NotFound),
        None => require_admin(me),
    }
}

/// GET /api/canned-responses: shared ones and mine, by name.
async fn list(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<Canned>>> {
    Ok(Json(
        sqlx::query_as(&format!("{SELECT} WHERE owner_id IS NULL OR owner_id = ? ORDER BY name COLLATE NOCASE, id"))
            .bind(me.id)
            .fetch_all(&state.db)
            .await?,
    ))
}

/// POST /api/canned-responses: `shared: true` needs an admin.
async fn create(State(state): State<AppState>, CurrentUser(me): CurrentUser, Json(input): Json<Input>) -> AppResult<Json<Canned>> {
    let (name, body) = check(&input)?;
    if input.shared {
        require_admin(&me)?;
    }
    let id = sqlx::query("INSERT INTO canned_responses (owner_id, name, body) VALUES (?, ?, ?)")
        .bind(if input.shared { None } else { Some(me.id) })
        .bind(name)
        .bind(body)
        .execute(&state.db)
        .await?
        .last_insert_rowid();
    Ok(Json(sqlx::query_as(&format!("{SELECT} WHERE id = ?")).bind(id).fetch_one(&state.db).await?))
}

/// PUT /api/canned-responses/{id}: name and text; `shared` can't change.
async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<Input>,
) -> AppResult<Json<Canned>> {
    let (name, body) = check(&input)?;
    may_change(&state.db, &me, id).await?;
    sqlx::query("UPDATE canned_responses SET name = ?, body = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?")
        .bind(name)
        .bind(body)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Json(sqlx::query_as(&format!("{SELECT} WHERE id = ?")).bind(id).fetch_one(&state.db).await?))
}

/// DELETE /api/canned-responses/{id}
async fn remove(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<()> {
    may_change(&state.db, &me, id).await?;
    sqlx::query("DELETE FROM canned_responses WHERE id = ?").bind(id).execute(&state.db).await?;
    Ok(())
}

/// Mounted at /api/canned-responses.
pub fn router() -> Router<AppState> {
    Router::new().route("/", get(list).post(create)).route("/{id}", put(update).delete(remove))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_input() {
        let ok = Input { name: "  Thanks ".into(), body: "Hi {contact}".into(), shared: false };
        assert_eq!(check(&ok).unwrap().0, "Thanks");
        assert!(check(&Input { name: " ".into(), body: "x".into(), shared: false }).is_err());
        assert!(check(&Input { name: "x".into(), body: "  ".into(), shared: false }).is_err());
    }

    #[tokio::test]
    async fn only_owners_and_admins_change() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let a = sqlx::query("INSERT INTO users (username) VALUES ('a')").execute(&db).await.unwrap().last_insert_rowid();
        let b = sqlx::query("INSERT INTO users (username) VALUES ('b')").execute(&db).await.unwrap().last_insert_rowid();
        let mine = sqlx::query("INSERT INTO canned_responses (owner_id, name, body) VALUES (?, 'n', 'b')")
            .bind(a)
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        let shared = sqlx::query("INSERT INTO canned_responses (name, body) VALUES ('s', 'b')").execute(&db).await.unwrap().last_insert_rowid();
        let ua = User::by_id(&db, a).await.unwrap().unwrap();
        let ub = User::by_id(&db, b).await.unwrap().unwrap();
        assert!(may_change(&db, &ua, mine).await.is_ok());
        assert!(matches!(may_change(&db, &ub, mine).await, Err(AppError::NotFound)));
        assert!(matches!(may_change(&db, &ua, shared).await, Err(AppError::Forbidden)));
    }
}
