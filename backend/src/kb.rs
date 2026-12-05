//! Knowledge base (migration 0047): markdown articles, `KB00001`.
//!
//! Any staff user can write, change and publish articles; their author or
//! an admin can delete one. An article is a **draft** (staff only) or
//! **published**, and **public** (also on the service portal, once
//! published) or **internal** (staff only).
//!
//! Search matches every word in the title, text or category, title
//! matches first; an article's number (`KB00003`) finds it directly.

use axum::{
    extract::{Path, Query, State},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    tickets::{format_prefixed, parse_prefixed},
    AppState,
};

pub const PREFIX: &str = "KB";
const MAX_WORDS: usize = 8;
const MAX_BODY: usize = 100_000;

pub fn format_id(id: i64) -> String {
    format_prefixed(PREFIX, id)
}

/// Accepts "KB00042", "kb42" or "42".
pub fn parse_id(s: &str) -> Option<i64> {
    parse_prefixed(PREFIX, s)
}

#[derive(Serialize)]
pub struct Article {
    pub id: String,
    pub title: String,
    pub body: String,
    pub category: String,
    pub status: String,
    pub audience: String,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    /// For the delete button: the author's user id.
    pub created_by_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

type Row = (i64, String, String, String, String, String, Option<String>, Option<String>, Option<i64>, String, String);

const SELECT: &str = "SELECT a.id, a.title, a.body, a.category, a.status, a.audience,
       COALESCE(NULLIF(c.display_name, ''), c.username), COALESCE(NULLIF(u.display_name, ''), u.username),
       a.created_by, a.created_at, a.updated_at
    FROM kb_articles a LEFT JOIN users c ON c.id = a.created_by LEFT JOIN users u ON u.id = a.updated_by";

fn article(r: Row) -> Article {
    Article {
        id: format_id(r.0),
        title: r.1,
        body: r.2,
        category: r.3,
        status: r.4,
        audience: r.5,
        created_by: r.6,
        updated_by: r.7,
        created_by_id: r.8,
        created_at: r.9,
        updated_at: r.10,
    }
}

/// A list entry: no body, just its start.
#[derive(Serialize)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub category: String,
    pub status: String,
    pub audience: String,
    pub excerpt: String,
    pub updated_at: String,
}

/// The start of an article's text, without markdown marks, for lists.
pub fn excerpt(body: &str) -> String {
    let text: String = body
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '>', '-', '*', ' ']).trim())
        .filter(|l| !l.is_empty() && !l.starts_with("```"))
        .collect::<Vec<_>>()
        .join(" ")
        .replace(['*', '`', '_'], "");
    if text.chars().count() > 160 {
        format!("{}…", text.chars().take(160).collect::<String>().trim_end())
    } else {
        text
    }
}

/// The words of a search, for LIKE (`%` and `_` escaped with `\`).
pub fn words(q: &str) -> Vec<String> {
    q.split_whitespace()
        .take(MAX_WORDS)
        .map(|w| format!("%{}%", w.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")))
        .collect()
}

/// Searches articles. `portal`: only published, public ones.
pub async fn search(db: &sqlx::SqlitePool, q: &str, portal: bool, status: Option<&str>, limit: i64) -> AppResult<Vec<Summary>> {
    let q = q.trim();
    // An article number finds that article.
    if let Some(id) = parse_id(q).filter(|_| q.len() > PREFIX.len() && q[..PREFIX.len()].eq_ignore_ascii_case(PREFIX)) {
        let found = list_where(db, &format!("a.id = {id}"), &[], portal, status, limit).await?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    let ws = words(q);
    let cond = ws
        .iter()
        .map(|_| "(a.title LIKE ? ESCAPE '\\' OR a.body LIKE ? ESCAPE '\\' OR a.category LIKE ? ESCAPE '\\')")
        .collect::<Vec<_>>()
        .join(" AND ");
    list_where(db, if cond.is_empty() { "1" } else { &cond }, &ws, portal, status, limit).await
}

async fn list_where(
    db: &sqlx::SqlitePool,
    cond: &str,
    ws: &[String],
    portal: bool,
    status: Option<&str>,
    limit: i64,
) -> AppResult<Vec<Summary>> {
    let scope = if portal { " AND a.status = 'published' AND a.audience = 'public'" } else { "" };
    let status_cond = if status.is_some() { " AND a.status = ?" } else { "" };
    // Title matches first, then the latest change.
    // (A bare number in ORDER BY would mean a column.)
    let rank = if ws.is_empty() { "NULL".to_string() } else { ws.iter().map(|_| "(a.title LIKE ? ESCAPE '\\')").collect::<Vec<_>>().join(" + ") };
    let sql = format!(
        "SELECT a.id, a.title, a.category, a.status, a.audience, a.body, a.updated_at FROM kb_articles a
         WHERE {cond}{scope}{status_cond} ORDER BY {rank} DESC, a.updated_at DESC, a.id DESC LIMIT ?"
    );
    let mut query = sqlx::query_as::<_, (i64, String, String, String, String, String, String)>(&sql);
    for w in ws {
        query = query.bind(w).bind(w).bind(w);
    }
    if let Some(s) = status {
        query = query.bind(s);
    }
    for w in ws {
        query = query.bind(w);
    }
    let rows = query.bind(limit).fetch_all(db).await?;
    Ok(rows
        .into_iter()
        .map(|(id, title, category, status, audience, body, updated_at)| Summary {
            id: format_id(id),
            title,
            category,
            status,
            audience,
            excerpt: excerpt(&body),
            updated_at,
        })
        .collect())
}

async fn one(db: &sqlx::SqlitePool, id: i64) -> AppResult<Article> {
    let r: Option<Row> = sqlx::query_as(&format!("{SELECT} WHERE a.id = ?")).bind(id).fetch_optional(db).await?;
    r.map(article).ok_or(AppError::NotFound)
}

fn path_id(s: &str) -> AppResult<i64> {
    parse_id(s).ok_or(AppError::NotFound)
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub q: String,
    /// draft or published; absent: both.
    pub status: Option<String>,
}

/// GET /api/kb?q=&status=: articles for staff, best matches first.
async fn list(State(state): State<AppState>, _u: CurrentUser, Query(q): Query<ListQuery>) -> AppResult<Json<Vec<Summary>>> {
    let status = q.status.as_deref().filter(|s| matches!(*s, "draft" | "published"));
    Ok(Json(search(&state.db, &q.q, false, status, 200).await?))
}

/// GET /api/kb/{id}
async fn get_one(State(state): State<AppState>, _u: CurrentUser, Path(id): Path<String>) -> AppResult<Json<Article>> {
    Ok(Json(one(&state.db, path_id(&id)?).await?))
}

#[derive(Deserialize)]
pub struct ArticleInput {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub category: String,
    pub status: String,
    pub audience: String,
}

fn check(a: &ArticleInput) -> AppResult<(String, String)> {
    let title = a.title.trim().to_string();
    let category = a.category.trim().to_string();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(AppError::BadRequest("a title of up to 200 characters is required".into()));
    }
    if category.chars().count() > 60 {
        return Err(AppError::BadRequest("the category can have at most 60 characters".into()));
    }
    if a.body.len() > MAX_BODY {
        return Err(AppError::BadRequest("the article is too long".into()));
    }
    if !matches!(a.status.as_str(), "draft" | "published") {
        return Err(AppError::BadRequest("status must be draft or published".into()));
    }
    if !matches!(a.audience.as_str(), "public" | "internal") {
        return Err(AppError::BadRequest("audience must be public or internal".into()));
    }
    Ok((title, category))
}

/// POST /api/kb
async fn create(State(state): State<AppState>, CurrentUser(me): CurrentUser, Json(a): Json<ArticleInput>) -> AppResult<Json<Article>> {
    let (title, category) = check(&a)?;
    let id = sqlx::query(
        "INSERT INTO kb_articles (title, body, category, status, audience, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&title)
    .bind(a.body.trim_end())
    .bind(&category)
    .bind(&a.status)
    .bind(&a.audience)
    .bind(me.id)
    .bind(me.id)
    .execute(&state.db)
    .await?
    .last_insert_rowid();
    Ok(Json(one(&state.db, id).await?))
}

/// PUT /api/kb/{id}
async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(a): Json<ArticleInput>,
) -> AppResult<Json<Article>> {
    let id = path_id(&id)?;
    let (title, category) = check(&a)?;
    let n = sqlx::query(
        "UPDATE kb_articles SET title = ?, body = ?, category = ?, status = ?, audience = ?, updated_by = ?,
            updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
    )
    .bind(&title)
    .bind(a.body.trim_end())
    .bind(&category)
    .bind(&a.status)
    .bind(&a.audience)
    .bind(me.id)
    .bind(id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(one(&state.db, id).await?))
}

/// DELETE /api/kb/{id}: its author or an admin.
async fn remove(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<String>) -> AppResult<()> {
    let a = one(&state.db, path_id(&id)?).await?;
    if a.created_by_id != Some(me.id) && !me.is_admin {
        return Err(AppError::Forbidden);
    }
    sqlx::query("DELETE FROM kb_articles WHERE id = ?").bind(path_id(&id)?).execute(&state.db).await?;
    Ok(())
}

/// GET /api/kb-categories: the categories in use, for suggestions.
async fn categories(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Vec<String>>> {
    Ok(Json(
        sqlx::query_scalar("SELECT DISTINCT category FROM kb_articles WHERE category <> '' ORDER BY category COLLATE NOCASE")
            .fetch_all(&state.db)
            .await?,
    ))
}

/// Mounted at /api/kb.
pub fn router() -> Router<AppState> {
    Router::new().route("/", get(list).post(create)).route("/{id}", get(get_one).put(update).delete(remove))
}

/// Mounted at /api/kb-categories.
pub fn categories_router() -> Router<AppState> {
    Router::new().route("/", get(categories))
}

// --- Service portal: published, public articles only ---

#[derive(Deserialize)]
pub struct PortalQuery {
    #[serde(default)]
    pub q: String,
    /// At most this many (default 50, at most 100).
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct PortalArticle {
    pub id: String,
    pub title: String,
    pub body: String,
    pub category: String,
    pub updated_at: String,
}

/// GET /api/portal/kb?q=&limit=
async fn portal_list(State(state): State<AppState>, _u: CurrentUser, Query(q): Query<PortalQuery>) -> AppResult<Json<Vec<Summary>>> {
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
    Ok(Json(search(&state.db, &q.q, true, None, limit).await?))
}

/// GET /api/portal/kb/{id}: a published, public article; anything else is 404.
async fn portal_one(State(state): State<AppState>, _u: CurrentUser, Path(id): Path<String>) -> AppResult<Json<PortalArticle>> {
    let a = one(&state.db, path_id(&id)?).await?;
    if a.status != "published" || a.audience != "public" {
        return Err(AppError::NotFound);
    }
    Ok(Json(PortalArticle { id: a.id, title: a.title, body: a.body, category: a.category, updated_at: a.updated_at }))
}

/// Mounted at /api/portal/kb.
pub fn portal_router() -> Router<AppState> {
    Router::new().route("/", get(portal_list)).route("/{id}", get(portal_one))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_excerpts() {
        assert_eq!(format_id(3), "KB00003");
        assert_eq!(parse_id("kb3"), Some(3));
        assert_eq!(excerpt("# Reset VPN\n\n1. Open **Settings**\n- Click `Reset`"), "Reset VPN 1. Open Settings Click Reset");
        assert!(excerpt(&"word ".repeat(100)).ends_with('…'));
    }

    #[test]
    fn search_words_are_escaped() {
        assert_eq!(words("vpn 100%  re_set"), vec!["%vpn%", "%100\\%%", "%re\\_set%"]);
        assert_eq!(words(&"a ".repeat(20)).len(), MAX_WORDS);
    }

    #[tokio::test]
    async fn search_and_portal_scope() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let add = |title: &str, body: &str, status: &str, audience: &str| {
            let (db, title, body, status, audience) = (db.clone(), title.to_string(), body.to_string(), status.to_string(), audience.to_string());
            async move {
                sqlx::query("INSERT INTO kb_articles (title, body, status, audience) VALUES (?, ?, ?, ?)")
                    .bind(title)
                    .bind(body)
                    .bind(status)
                    .bind(audience)
                    .execute(&db)
                    .await
                    .unwrap()
                    .last_insert_rowid()
            }
        };
        let body_hit = add("Printer guide", "If the VPN drops, reconnect.", "published", "public").await;
        let title_hit = add("VPN drops every hour", "Update the client.", "published", "public").await;
        let internal = add("VPN server restart", "Internal steps.", "published", "internal").await;
        let draft = add("VPN draft", "Not done.", "draft", "public").await;

        let ids = |v: Vec<Summary>| v.into_iter().map(|s| parse_id(&s.id).unwrap()).collect::<Vec<_>>();
        // Staff see everything; title matches first.
        let staff = ids(search(&db, "vpn", false, None, 50).await.unwrap());
        assert_eq!(staff.len(), 4);
        assert_eq!(*staff.last().unwrap(), body_hit);
        // The portal sees published, public articles only.
        let portal = ids(search(&db, "vpn", true, None, 50).await.unwrap());
        assert_eq!(portal, vec![title_hit, body_hit]);
        assert!(!portal.contains(&internal) && !portal.contains(&draft));
        // Every word must match; numbers find articles; % is literal.
        assert_eq!(ids(search(&db, "vpn hour", true, None, 50).await.unwrap()), vec![title_hit]);
        assert_eq!(ids(search(&db, &format_id(internal), false, None, 50).await.unwrap()), vec![internal]);
        assert!(search(&db, &format_id(internal), true, None, 50).await.unwrap().iter().all(|s| s.id != format_id(internal)));
        assert!(search(&db, "%", true, None, 50).await.unwrap().is_empty());
        assert_eq!(ids(search(&db, "", false, Some("draft"), 50).await.unwrap()), vec![draft]);
    }
}
