//! Images pasted into ticket notes. The browser uploads the image to the
//! ticket, gets back a URL (`/api/images/<token>`) and puts it in the note's
//! markdown as `![image](url)`. Serving an image needs a session; public note
//! emails carry their images inline instead (see `notes::deliver`).

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::header,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use rand_core::{OsRng, RngCore};
use serde::Serialize;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    notes, AppState,
};

/// The largest image accepted, in bytes.
pub const MAX_BYTES: usize = 10 * 1024 * 1024;

/// The URL prefix a note uses to refer to an uploaded image.
pub const URL_PREFIX: &str = "/api/images/";

/// The image type, from the file's first bytes rather than what the browser
/// claims. Only raster formats browsers show safely; SVG can carry scripts
/// and is refused.
pub fn sniff(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// The token in an image URL written by OneTicket, if `url` is one.
pub fn token_from_url(url: &str) -> Option<&str> {
    let token = url.strip_prefix(URL_PREFIX)?;
    (token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit())).then_some(token)
}

fn new_token() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Serialize)]
pub struct Uploaded {
    pub url: String,
}

/// POST /api/tickets/{id}/images with the raw image as the body.
pub async fn upload(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Uploaded>> {
    let ticket_id = notes::ticket_id(&state, &id).await?;
    crate::tickets::ensure_not_closed(&state.db, ticket_id).await?;
    let content_type =
        sniff(&body).ok_or_else(|| AppError::BadRequest("only PNG, JPEG, GIF and WebP images can be added".into()))?;
    let token = new_token();
    sqlx::query("INSERT INTO note_images (token, ticket_id, uploaded_by, content_type, data) VALUES (?, ?, ?, ?, ?)")
        .bind(&token)
        .bind(ticket_id)
        .bind(me.id)
        .bind(content_type)
        .bind(body.as_ref())
        .execute(&state.db)
        .await?;
    Ok(Json(Uploaded { url: format!("{URL_PREFIX}{token}") }))
}

/// The route for `upload`, with a body limit big enough for an image.
pub fn upload_route() -> axum::routing::MethodRouter<AppState> {
    post(upload).layer(DefaultBodyLimit::max(MAX_BYTES))
}

pub struct Image {
    pub content_type: String,
    pub data: Vec<u8>,
}

pub async fn load(db: &sqlx::SqlitePool, token: &str) -> AppResult<Option<Image>> {
    let row: Option<(String, Vec<u8>)> = sqlx::query_as("SELECT content_type, data FROM note_images WHERE token = ?")
        .bind(token)
        .fetch_optional(db)
        .await?;
    Ok(row.map(|(content_type, data)| Image { content_type, data }))
}

async fn get_one(
    State(state): State<AppState>,
    _u: CurrentUser,
    Path(token): Path<String>,
) -> AppResult<impl IntoResponse> {
    let img = load(&state.db, &token).await?.ok_or(AppError::NotFound)?;
    Ok((
        [
            (header::CONTENT_TYPE, img.content_type),
            // Images never change once uploaded.
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'".into()),
        ],
        img.data,
    ))
}

/// Mounted at /api/images.
pub fn router() -> Router<AppState> {
    Router::new().route("/{token}", get(get_one))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_image_types() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(sniff(b"\xff\xd8\xff\xe0"), Some("image/jpeg"));
        assert_eq!(sniff(b"GIF89a..."), Some("image/gif"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
        assert_eq!(sniff(b""), None);
    }

    #[test]
    fn tokens_only_from_our_urls() {
        let t = new_token();
        assert_eq!(token_from_url(&format!("/api/images/{t}")), Some(t.as_str()));
        assert_eq!(token_from_url("/api/images/../users"), None);
        assert_eq!(token_from_url("https://example.com/a.png"), None);
    }
}
