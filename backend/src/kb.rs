//! Knowledge base (migrations 0047, 0048): markdown articles, `KB00001`,
//! in nested folders.
//!
//! Any staff user can write, change and publish articles; their author or
//! an admin can delete one. An article is a **draft** (staff only) or
//! **published**, and **public** (also on the service portal, once
//! published) or **internal** (staff only).
//!
//! Search matches every word in the title or text, title matches first; an
//! article's number (`KB00003`) finds it directly. The tree (folders and
//! article titles) is what the sidebar shows; on the portal it holds only
//! published, public articles and the folders that lead to them.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    routing::{get, put},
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
    pub folder_id: Option<i64>,
    /// "Using OneTicket / Tickets"; empty at the top.
    pub folder: String,
    pub status: String,
    pub audience: String,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    /// For the delete button: the author's user id.
    pub created_by_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

type Row = (i64, String, String, Option<i64>, String, String, Option<String>, Option<String>, Option<i64>, String, String);

const SELECT: &str = "SELECT a.id, a.title, a.body, a.folder_id, a.status, a.audience,
       COALESCE(NULLIF(c.display_name, ''), c.username), COALESCE(NULLIF(u.display_name, ''), u.username),
       a.created_by, a.created_at, a.updated_at
    FROM kb_articles a LEFT JOIN users c ON c.id = a.created_by LEFT JOIN users u ON u.id = a.updated_by";

fn article(r: Row, paths: &HashMap<i64, String>) -> Article {
    Article {
        id: format_id(r.0),
        title: r.1,
        body: r.2,
        folder_id: r.3,
        folder: r.3.and_then(|f| paths.get(&f).cloned()).unwrap_or_default(),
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
    /// The folder's path, e.g. "Using OneTicket / Tickets".
    pub folder: String,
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
        .map(|_| "(a.title LIKE ? ESCAPE '\\' OR a.body LIKE ? ESCAPE '\\')")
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
        "SELECT a.id, a.title, a.folder_id, a.status, a.audience, a.body, a.updated_at FROM kb_articles a
         WHERE {cond}{scope}{status_cond} ORDER BY {rank} DESC, a.updated_at DESC, a.id DESC LIMIT ?"
    );
    let mut query = sqlx::query_as::<_, (i64, String, Option<i64>, String, String, String, String)>(&sql);
    for w in ws {
        query = query.bind(w).bind(w);
    }
    if let Some(s) = status {
        query = query.bind(s);
    }
    for w in ws {
        query = query.bind(w);
    }
    let rows = query.bind(limit).fetch_all(db).await?;
    let paths = folder_paths(db).await?;
    Ok(rows
        .into_iter()
        .map(|(id, title, folder, status, audience, body, updated_at)| Summary {
            id: format_id(id),
            title,
            folder: folder.and_then(|f| paths.get(&f).cloned()).unwrap_or_default(),
            status,
            audience,
            excerpt: excerpt(&body),
            updated_at,
        })
        .collect())
}

async fn one(db: &sqlx::SqlitePool, id: i64) -> AppResult<Article> {
    let r: Option<Row> = sqlx::query_as(&format!("{SELECT} WHERE a.id = ?")).bind(id).fetch_optional(db).await?;
    let paths = folder_paths(db).await?;
    r.map(|r| article(r, &paths)).ok_or(AppError::NotFound)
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
    pub folder_id: Option<i64>,
    pub status: String,
    pub audience: String,
}

async fn check(db: &sqlx::SqlitePool, a: &ArticleInput) -> AppResult<String> {
    let title = a.title.trim().to_string();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(AppError::BadRequest("a title of up to 200 characters is required".into()));
    }
    if let Some(f) = a.folder_id {
        folder_exists(db, f).await?;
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
    Ok(title)
}

/// POST /api/kb
async fn create(State(state): State<AppState>, CurrentUser(me): CurrentUser, Json(a): Json<ArticleInput>) -> AppResult<Json<Article>> {
    let title = check(&state.db, &a).await?;
    let id = sqlx::query(
        "INSERT INTO kb_articles (title, body, folder_id, status, audience, created_by, updated_by, position)
         VALUES (?, ?, ?, ?, ?, ?, ?, (SELECT COALESCE(MAX(position), -1) + 1 FROM kb_articles WHERE folder_id IS ?))",
    )
    .bind(&title)
    .bind(a.body.trim_end())
    .bind(a.folder_id)
    .bind(&a.status)
    .bind(&a.audience)
    .bind(me.id)
    .bind(me.id)
    .bind(a.folder_id)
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
    let title = check(&state.db, &a).await?;
    let n = sqlx::query(
        "UPDATE kb_articles SET title = ?, body = ?, folder_id = ?, status = ?, audience = ?, updated_by = ?,
            updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?",
    )
    .bind(&title)
    .bind(a.body.trim_end())
    .bind(a.folder_id)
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

// --- Folders and the tree ---

#[derive(Serialize, sqlx::FromRow, Clone)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,
    pub position: i64,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct TreeArticle {
    pub id: i64,
    pub title: String,
    pub folder_id: Option<i64>,
    pub status: String,
    pub audience: String,
    pub position: i64,
}

#[derive(Serialize)]
pub struct Tree {
    pub folders: Vec<Folder>,
    /// `id` here is the article's number as text, like everywhere else.
    pub articles: Vec<TreeEntry>,
}

#[derive(Serialize)]
pub struct TreeEntry {
    pub id: String,
    pub title: String,
    pub folder_id: Option<i64>,
    pub status: String,
    pub audience: String,
}

async fn folders(db: &sqlx::SqlitePool) -> AppResult<Vec<Folder>> {
    Ok(sqlx::query_as("SELECT id, name, parent_id, position FROM kb_folders ORDER BY position, name COLLATE NOCASE, id")
        .fetch_all(db)
        .await?)
}

/// Each folder's path from the top, "Using OneTicket / Tickets".
pub fn paths(folders: &[Folder]) -> HashMap<i64, String> {
    let by_id: HashMap<i64, &Folder> = folders.iter().map(|f| (f.id, f)).collect();
    folders
        .iter()
        .map(|f| {
            let mut names = vec![f.name.clone()];
            let mut at = f.parent_id;
            // The depth cap guards against a loop that should never exist.
            while let Some(p) = at.and_then(|p| by_id.get(&p)).filter(|_| names.len() < 32) {
                names.push(p.name.clone());
                at = p.parent_id;
            }
            names.reverse();
            (f.id, names.join(" / "))
        })
        .collect()
}

async fn folder_paths(db: &sqlx::SqlitePool) -> AppResult<HashMap<i64, String>> {
    Ok(paths(&folders(db).await?))
}

async fn folder_exists(db: &sqlx::SqlitePool, id: i64) -> AppResult<()> {
    let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM kb_folders WHERE id = ?)").bind(id).fetch_one(db).await?;
    if ok { Ok(()) } else { Err(AppError::BadRequest("that folder doesn't exist".into())) }
}

/// The folders that lead to the given articles' folders, for the portal.
pub fn prune(folders: Vec<Folder>, used: &[Option<i64>]) -> Vec<Folder> {
    let parent: HashMap<i64, Option<i64>> = folders.iter().map(|f| (f.id, f.parent_id)).collect();
    let mut keep = std::collections::HashSet::new();
    for mut at in used.iter().copied() {
        while let Some(f) = at {
            if !keep.insert(f) {
                break;
            }
            at = parent.get(&f).copied().flatten();
        }
    }
    folders.into_iter().filter(|f| keep.contains(&f.id)).collect()
}

async fn tree(db: &sqlx::SqlitePool, portal: bool) -> AppResult<Tree> {
    let scope = if portal { "WHERE status = 'published' AND audience = 'public'" } else { "" };
    let articles: Vec<TreeArticle> = sqlx::query_as(&format!(
        "SELECT id, title, folder_id, status, audience, position FROM kb_articles {scope} ORDER BY position, title COLLATE NOCASE, id"
    ))
    .fetch_all(db)
    .await?;
    let mut all = folders(db).await?;
    if portal {
        all = prune(all, &articles.iter().map(|a| a.folder_id).collect::<Vec<_>>());
    }
    Ok(Tree {
        folders: all,
        articles: articles
            .into_iter()
            .map(|a| TreeEntry { id: format_id(a.id), title: a.title, folder_id: a.folder_id, status: a.status, audience: a.audience })
            .collect(),
    })
}

/// GET /api/kb/tree: every folder and article title, for the sidebar.
async fn staff_tree(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Tree>> {
    Ok(Json(tree(&state.db, false).await?))
}

#[derive(Deserialize)]
pub struct FolderInput {
    pub name: String,
    pub parent_id: Option<i64>,
}

async fn check_folder(db: &sqlx::SqlitePool, id: Option<i64>, f: &FolderInput) -> AppResult<String> {
    let name = f.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(AppError::BadRequest("a folder name of up to 80 characters is required".into()));
    }
    if let Some(p) = f.parent_id {
        folder_exists(db, p).await?;
        // A folder can't go inside itself or one of its own folders.
        if let Some(id) = id {
            let all = folders(db).await?;
            let parent: HashMap<i64, Option<i64>> = all.iter().map(|f| (f.id, f.parent_id)).collect();
            let mut at = Some(p);
            while let Some(x) = at {
                if x == id {
                    return Err(AppError::BadRequest("a folder can't go inside itself".into()));
                }
                at = parent.get(&x).copied().flatten();
            }
        }
    }
    Ok(name)
}

/// POST /api/kb-folders
async fn create_folder(State(state): State<AppState>, _u: CurrentUser, Json(f): Json<FolderInput>) -> AppResult<Json<Folder>> {
    let name = check_folder(&state.db, None, &f).await?;
    let id = sqlx::query(
        "INSERT INTO kb_folders (name, parent_id, position)
         VALUES (?, ?, (SELECT COALESCE(MAX(position), -1) + 1 FROM kb_folders WHERE parent_id IS ?))",
    )
    .bind(&name)
    .bind(f.parent_id)
    .bind(f.parent_id)
    .execute(&state.db)
    .await?
    .last_insert_rowid();
    Ok(Json(Folder { id, name, parent_id: f.parent_id, position: 0 }))
}

/// PUT /api/kb-folders/{id}: rename or move.
async fn update_folder(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(id): Path<i64>,
    Json(f): Json<FolderInput>,
) -> AppResult<Json<Folder>> {
    let name = check_folder(&state.db, Some(id), &f).await?;
    let n = sqlx::query("UPDATE kb_folders SET name = ?, parent_id = ? WHERE id = ?")
        .bind(&name)
        .bind(f.parent_id)
        .bind(id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(Folder { id, name, parent_id: f.parent_id, position: 0 }))
}

/// DELETE /api/kb-folders/{id}: only an empty folder.
async fn delete_folder(State(state): State<AppState>, _u: CurrentUser, Path(id): Path<i64>) -> AppResult<()> {
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM kb_articles WHERE folder_id = ?1) OR EXISTS (SELECT 1 FROM kb_folders WHERE parent_id = ?1)",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    if used {
        return Err(AppError::Conflict("move or delete what's in this folder first".into()));
    }
    let n = sqlx::query("DELETE FROM kb_folders WHERE id = ?").bind(id).execute(&state.db).await?.rows_affected();
    if n == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

/// Mounted at /api/kb.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/tree", get(staff_tree))
        .route("/{id}", get(get_one).put(update).delete(remove))
}

/// Mounted at /api/kb-folders.
pub fn folders_router() -> Router<AppState> {
    Router::new().route("/", axum::routing::post(create_folder)).route("/{id}", put(update_folder).delete(delete_folder))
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
    pub folder: String,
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
    Ok(Json(PortalArticle { id: a.id, title: a.title, body: a.body, folder: a.folder, updated_at: a.updated_at }))
}

/// GET /api/portal/kb/tree: published, public articles and their folders.
async fn portal_tree(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Tree>> {
    Ok(Json(tree(&state.db, true).await?))
}

/// Mounted at /api/portal/kb.
pub fn portal_router() -> Router<AppState> {
    Router::new().route("/", get(portal_list)).route("/tree", get(portal_tree)).route("/{id}", get(portal_one))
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
        let body_hit = add("Printer guide", "If the zorblax drops, reconnect.", "published", "public").await;
        let title_hit = add("Zorblax drops every hour", "Update the client.", "published", "public").await;
        let internal = add("Zorblax server restart", "Internal steps.", "published", "internal").await;
        let draft = add("Zorblax draft", "Not done.", "draft", "public").await;

        let ids = |v: Vec<Summary>| v.into_iter().map(|s| parse_id(&s.id).unwrap()).collect::<Vec<_>>();
        // Staff see everything; title matches first.
        let staff = ids(search(&db, "zorblax", false, None, 50).await.unwrap());
        assert_eq!(staff.len(), 4);
        assert_eq!(*staff.last().unwrap(), body_hit);
        // The portal sees published, public articles only.
        let portal = ids(search(&db, "zorblax", true, None, 50).await.unwrap());
        assert_eq!(portal, vec![title_hit, body_hit]);
        assert!(!portal.contains(&internal) && !portal.contains(&draft));
        // Every word must match; numbers find articles; % is literal.
        assert_eq!(ids(search(&db, "zorblax hour", true, None, 50).await.unwrap()), vec![title_hit]);
        assert_eq!(ids(search(&db, &format_id(internal), false, None, 50).await.unwrap()), vec![internal]);
        assert!(search(&db, &format_id(internal), true, None, 50).await.unwrap().iter().all(|s| s.id != format_id(internal)));
        assert!(search(&db, "%", true, None, 50).await.unwrap().is_empty());
        assert_eq!(ids(search(&db, "", false, Some("draft"), 50).await.unwrap()), vec![draft]);
    }

    #[tokio::test]
    async fn default_articles_and_the_portal_tree() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let staff = tree(&db, false).await.unwrap();
        assert_eq!(staff.articles.len(), 22);
        let p = paths(&staff.folders);
        let tickets = staff.folders.iter().find(|f| f.name == "Tickets").unwrap();
        assert_eq!(p[&tickets.id], "Using OneTicket / Tickets");
        // The portal tree: only articles for everyone, and the folders leading to them.
        let portal = tree(&db, true).await.unwrap();
        assert_eq!(portal.articles.len(), 4);
        assert_eq!(portal.folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["Getting help"]);
        assert!(portal.articles.iter().all(|a| a.audience == "public" && a.status == "published"));
    }

    #[test]
    fn prune_keeps_the_way_down() {
        let f = |id, parent| Folder { id, name: format!("f{id}"), parent_id: parent, position: 0 };
        let all = vec![f(1, None), f(2, Some(1)), f(3, Some(2)), f(4, None), f(5, Some(1))];
        let kept: Vec<i64> = prune(all, &[Some(3), None]).iter().map(|f| f.id).collect();
        assert_eq!(kept, vec![1, 2, 3]);
    }
}
