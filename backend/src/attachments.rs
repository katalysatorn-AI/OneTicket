//! File attachments: any file (logs, PDFs, ...) on a ticket or one of its
//! notes, up to `ticket_settings.attachment_max_mb` (admins set it, at most
//! HARD_MAX_MB). Files live in the database (migration 0041), so they're
//! encrypted and backed up with it.
//!
//! Upload: `POST /api/tickets/{id}/attachments?name=report.pdf[&note_id=7]`
//! with the raw file as the body. Downloads are always served as
//! attachments (never shown inline), so an uploaded HTML or SVG file can't
//! run in OneTicket's pages.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap},
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    notes, AppState,
};

/// The most an admin can allow, in MB; also the request body limit.
pub const HARD_MAX_MB: i64 = 100;

#[derive(Serialize, sqlx::FromRow)]
pub struct Attachment {
    pub id: i64,
    pub note_id: Option<i64>,
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    pub uploaded_by: Option<String>,
    pub uploaded_by_id: Option<i64>,
    pub created_at: String,
}

const SELECT: &str = "SELECT a.id, a.note_id, a.filename, a.content_type, a.size,
       COALESCE(NULLIF(u.display_name, ''), u.username) AS uploaded_by, a.uploaded_by AS uploaded_by_id, a.created_at
    FROM ticket_attachments a LEFT JOIN users u ON u.id = a.uploaded_by";

/// A file name that's safe to store and send back: no path, no control
/// characters, at most 200 characters; "file" if nothing is left.
pub fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base.chars().filter(|c| !c.is_control()).collect::<String>().trim().trim_matches('.').to_string();
    let cleaned: String = cleaned.chars().take(200).collect();
    if cleaned.is_empty() { "file".into() } else { cleaned }
}

/// A Content-Type that's only a plain `type/subtype`, else octet-stream.
fn clean_type(v: Option<&str>) -> String {
    let t = v.unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let ok = t.len() <= 100
        && t.split_once('/').is_some_and(|(a, b)| {
            !a.is_empty() && !b.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || "/.+-".contains(c))
        });
    if ok { t } else { "application/octet-stream".into() }
}

/// `Content-Disposition: attachment` with the name, ASCII-safe and UTF-8.
pub fn disposition(name: &str) -> String {
    let ascii: String =
        name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
    let encoded: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>().replace('+', "%20");
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

#[derive(Deserialize)]
pub struct UploadQuery {
    pub name: String,
    pub note_id: Option<i64>,
}

/// GET /api/tickets/{id}/attachments: the ticket's files, oldest first.
async fn list(State(state): State<AppState>, _u: CurrentUser, Path(id): Path<String>) -> AppResult<Json<Vec<Attachment>>> {
    let ticket = notes::ticket_id(&state, &id).await?;
    Ok(Json(sqlx::query_as(&format!("{SELECT} WHERE a.ticket_id = ? ORDER BY a.id")).bind(ticket).fetch_all(&state.db).await?))
}

/// POST /api/tickets/{id}/attachments?name=…[&note_id=…], raw body.
async fn upload(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Query(q): Query<UploadQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Attachment>> {
    let ticket = notes::ticket_id(&state, &id).await?;
    crate::tickets::ensure_not_closed(&state.db, ticket).await?;
    if body.is_empty() {
        return Err(AppError::BadRequest("the file is empty".into()));
    }
    let max_mb: i64 = sqlx::query_scalar("SELECT attachment_max_mb FROM ticket_settings WHERE id = 1").fetch_one(&state.db).await?;
    if body.len() as i64 > max_mb * 1024 * 1024 {
        return Err(AppError::BadRequest(format!("files can be at most {max_mb} MB")));
    }
    if let Some(note) = q.note_id {
        let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ticket_notes WHERE id = ? AND ticket_id = ?)")
            .bind(note)
            .bind(ticket)
            .fetch_one(&state.db)
            .await?;
        if !ok {
            return Err(AppError::BadRequest("that note isn't on this ticket".into()));
        }
    }
    let name = clean_name(&q.name);
    let content_type = clean_type(headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()));
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    let aid = sqlx::query(
        "INSERT INTO ticket_attachments (ticket_id, note_id, filename, content_type, size, data, uploaded_by)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(ticket)
    .bind(q.note_id)
    .bind(&name)
    .bind(&content_type)
    .bind(body.len() as i64)
    .bind(body.as_ref())
    .bind(me.id)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    sqlx::query("UPDATE tickets SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?").bind(ticket).execute(&mut *tx).await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(sqlx::query_as(&format!("{SELECT} WHERE a.id = ?")).bind(aid).fetch_one(&state.db).await?))
}

/// GET /api/attachments/{id}: the file, as a download.
async fn download(State(state): State<AppState>, _u: CurrentUser, Path(id): Path<i64>) -> AppResult<impl IntoResponse> {
    let (name, data): (String, Vec<u8>) = sqlx::query_as("SELECT filename, data FROM ticket_attachments WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, disposition(&name)),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".into()),
            (header::CACHE_CONTROL, "private, max-age=3600".into()),
        ],
        data,
    ))
}

/// DELETE /api/attachments/{id}: by whoever added it, or an admin; not on
/// closed tickets.
async fn remove(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<()> {
    let row: Option<(i64, Option<i64>)> =
        sqlx::query_as("SELECT ticket_id, uploaded_by FROM ticket_attachments WHERE id = ?").bind(id).fetch_optional(&state.db).await?;
    let (ticket, by) = row.ok_or(AppError::NotFound)?;
    if by != Some(me.id) && !me.is_admin {
        return Err(AppError::Forbidden);
    }
    crate::tickets::ensure_not_closed(&state.db, ticket).await?;
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    sqlx::query("DELETE FROM ticket_attachments WHERE id = ?").bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE tickets SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?").bind(ticket).execute(&mut *tx).await?;
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}

/// For tickets.rs: `/api/tickets/{id}/attachments`.
pub fn ticket_route() -> axum::routing::MethodRouter<AppState> {
    get(list).post(upload).layer(DefaultBodyLimit::max((HARD_MAX_MB * 1024 * 1024) as usize))
}

/// Mounted at /api/attachments.
pub fn router() -> Router<AppState> {
    Router::new().route("/{id}", get(download).delete(remove))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_names_and_types() {
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("C:\\logs\\app.log"), "app.log");
        assert_eq!(clean_name("  report\u{0}.pdf "), "report.pdf");
        assert_eq!(clean_name(".."), "file");
        assert_eq!(clean_name(&"a".repeat(300)).len(), 200);
        assert_eq!(clean_type(Some("application/pdf")), "application/pdf");
        assert_eq!(clean_type(Some("text/plain; charset=utf-8")), "text/plain");
        assert_eq!(clean_type(Some("text/html\r\nX: y")), "application/octet-stream");
        assert_eq!(clean_type(None), "application/octet-stream");
    }

    #[test]
    fn downloads_never_show_inline() {
        assert_eq!(disposition("report.pdf"), "attachment; filename=\"report.pdf\"; filename*=UTF-8''report.pdf");
        assert_eq!(
            disposition("naïve \"x\".txt"),
            "attachment; filename=\"na_ve _x_.txt\"; filename*=UTF-8''na%C3%AFve%20%22x%22.txt"
        );
    }

    #[tokio::test]
    async fn files_show_in_the_history() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        let t = sqlx::query("INSERT INTO tickets (title) VALUES ('t')").execute(&db).await.unwrap().last_insert_rowid();
        sqlx::query("INSERT INTO ticket_attachments (ticket_id, filename, size, data) VALUES (?, 'app.log', 3, x'616263')")
            .bind(t)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM ticket_attachments").execute(&db).await.unwrap();
        let events: Vec<(Option<String>, Option<String>)> =
            sqlx::query_as("SELECT old_value, new_value FROM ticket_events WHERE field = 'attachment' ORDER BY id")
                .fetch_all(&db)
                .await
                .unwrap();
        assert_eq!(events, vec![(None, Some("app.log".into())), (Some("app.log".into()), None)]);
    }
}
