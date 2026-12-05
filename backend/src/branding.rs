//! Personalisation: the instance's title, shown in the browser tab and the
//! top-left of the app, so environments (production, non-production, ...)
//! are easy to tell apart. Admins set it in Settings; `ONETICKET_TITLE` in
//! the environment overrides it (and locks it in Settings), so an instance
//! keeps its own title even when its database is a copy of another one's.
//!
//! Admins can also upload a logo, shown before the title. Without one the
//! browser draws the default: a rounded square with the first letter of the
//! site's domain.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::header,
    response::IntoResponse,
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

pub const DEFAULT_TITLE: &str = "OneTicket";
const MAX_TITLE: usize = 60;
/// The largest logo accepted, in bytes. It shows at 24 px, so this is plenty.
const MAX_LOGO_BYTES: usize = 1024 * 1024;

#[derive(Serialize)]
pub struct Branding {
    /// The title to show.
    pub title: String,
    /// The title saved in Settings (None: the default).
    pub saved_title: Option<String>,
    pub default_title: &'static str,
    /// Set by ONETICKET_TITLE, so it can't be changed in Settings.
    pub locked: bool,
    /// The uploaded logo's URL, or None for the default (the domain's
    /// initial). The URL changes with every upload.
    pub logo: Option<String>,
    /// Colours of History entries; null means the default.
    pub history_colours: HistoryColours,
}

/// History entry colours (Settings > Personalisation), as `#rrggbb` or
/// null for the default: public notes (the accent colour), internal notes
/// (amber) and changes (violet).
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct HistoryColours {
    pub public: Option<String>,
    pub internal: Option<String>,
    pub change: Option<String>,
}

/// A colour as stored: `#rrggbb` in lower case (also accepts `#rgb` and no
/// `#`), or None for empty.
fn clean_colour(c: Option<&str>) -> AppResult<Option<String>> {
    let Some(c) = c.map(str::trim).filter(|c| !c.is_empty()) else { return Ok(None) };
    let hex = c.strip_prefix('#').unwrap_or(c).to_ascii_lowercase();
    if !hex.chars().all(|ch| ch.is_ascii_hexdigit()) || !matches!(hex.len(), 3 | 6) {
        return Err(AppError::BadRequest(format!("{c:?} is not a colour: use a hex code such as #d4a017")));
    }
    let hex = if hex.len() == 3 { hex.chars().flat_map(|ch| [ch, ch]).collect() } else { hex };
    Ok(Some(format!("#{hex}")))
}

async fn load(state: &AppState) -> AppResult<Branding> {
    #[allow(clippy::type_complexity)]
    let (saved, logo_updated_at, public, internal, change): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT title, CASE WHEN logo IS NULL THEN NULL ELSE logo_updated_at END,
                colour_public, colour_internal, colour_change
         FROM branding WHERE id = 1",
    )
    .fetch_one(&state.db)
    .await?;
    let env = state.config.title.clone();
    Ok(Branding {
        title: env.clone().or_else(|| saved.clone()).unwrap_or_else(|| DEFAULT_TITLE.into()),
        saved_title: saved,
        default_title: DEFAULT_TITLE,
        locked: env.is_some(),
        logo: logo_updated_at.map(|v| format!("/api/branding/logo?v={}", v.replace([' ', ':'], ""))),
        history_colours: HistoryColours { public, internal, change },
    })
}

/// GET /api/branding: no session needed, as the sign-in page shows it too.
async fn get_branding(State(state): State<AppState>) -> AppResult<Json<Branding>> {
    Ok(Json(load(&state).await?))
}

#[derive(Deserialize)]
pub struct BrandingInput {
    /// Empty or null: back to the default.
    pub title: Option<String>,
}

/// Trims the title; empty means the default (None).
fn clean_title(t: Option<&str>) -> AppResult<Option<String>> {
    let t = t.map(str::trim).filter(|t| !t.is_empty());
    if t.is_some_and(|t| t.chars().count() > MAX_TITLE || t.chars().any(char::is_control)) {
        return Err(AppError::BadRequest(format!("the title can be up to {MAX_TITLE} characters, on one line")));
    }
    Ok(t.map(str::to_string))
}

/// PUT /api/branding (admin).
async fn put_branding(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<BrandingInput>,
) -> AppResult<Json<Branding>> {
    require_admin(&me)?;
    if state.config.title.is_some() {
        return Err(AppError::Conflict("the title is set by ONETICKET_TITLE on the server".into()));
    }
    sqlx::query("UPDATE branding SET title = ? WHERE id = 1")
        .bind(clean_title(req.title.as_deref())?)
        .execute(&state.db)
        .await?;
    Ok(Json(load(&state).await?))
}

/// PUT /api/branding/history-colours (admin): `{public, internal, change}`,
/// each a hex code or null / empty for the default.
async fn put_history_colours(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<HistoryColours>,
) -> AppResult<Json<Branding>> {
    require_admin(&me)?;
    sqlx::query("UPDATE branding SET colour_public = ?, colour_internal = ?, colour_change = ? WHERE id = 1")
        .bind(clean_colour(req.public.as_deref())?)
        .bind(clean_colour(req.internal.as_deref())?)
        .bind(clean_colour(req.change.as_deref())?)
        .execute(&state.db)
        .await?;
    Ok(Json(load(&state).await?))
}

/// GET /api/branding/logo: no session needed, as the sign-in page shows it.
async fn get_logo(State(state): State<AppState>) -> AppResult<impl IntoResponse> {
    let row: Option<(Vec<u8>, String)> =
        sqlx::query_as("SELECT logo, logo_type FROM branding WHERE id = 1 AND logo IS NOT NULL")
            .fetch_optional(&state.db)
            .await?;
    let (data, content_type) = row.ok_or(AppError::NotFound)?;
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            // The URL carries ?v=<upload time>, so a new logo gets a new URL.
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'".into()),
        ],
        data,
    ))
}

/// PUT /api/branding/logo with the raw image as the body (admin). PNG, JPEG,
/// GIF or WebP, as for note images; SVG is refused as it can carry scripts.
async fn put_logo(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    body: Bytes,
) -> AppResult<Json<Branding>> {
    require_admin(&me)?;
    let content_type = crate::images::sniff(&body)
        .ok_or_else(|| AppError::BadRequest("the logo must be a PNG, JPEG, GIF or WebP image".into()))?;
    sqlx::query(
        "UPDATE branding SET logo = ?, logo_type = ?, \
         logo_updated_at = strftime('%Y-%m-%dT%H:%M:%f', 'now') WHERE id = 1",
    )
    .bind(body.as_ref())
    .bind(content_type)
    .execute(&state.db)
    .await?;
    Ok(Json(load(&state).await?))
}

/// DELETE /api/branding/logo (admin): back to the default.
async fn delete_logo(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Branding>> {
    require_admin(&me)?;
    sqlx::query("UPDATE branding SET logo = NULL, logo_type = NULL, logo_updated_at = NULL WHERE id = 1")
        .execute(&state.db)
        .await?;
    Ok(Json(load(&state).await?))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(get_branding).put(put_branding))
        .route("/history-colours", axum::routing::put(put_history_colours))
        .route("/logo", get(get_logo).put(put_logo).delete(delete_logo).layer(DefaultBodyLimit::max(MAX_LOGO_BYTES)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_colours() {
        assert_eq!(clean_colour(Some(" #D4A017 ")).unwrap().as_deref(), Some("#d4a017"));
        assert_eq!(clean_colour(Some("abc")).unwrap().as_deref(), Some("#aabbcc"));
        assert_eq!(clean_colour(Some("")).unwrap(), None);
        assert_eq!(clean_colour(None).unwrap(), None);
        for bad in ["red", "#12345", "#ggg", "#1234567", "url(x)"] {
            assert!(clean_colour(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn cleans_titles() {
        assert_eq!(clean_title(Some("  OneTicket (non-prod) ")).unwrap(), Some("OneTicket (non-prod)".into()));
        assert_eq!(clean_title(Some("   ")).unwrap(), None);
        assert_eq!(clean_title(None).unwrap(), None);
        assert!(clean_title(Some(&"x".repeat(MAX_TITLE + 1))).is_err());
        assert!(clean_title(Some("two\nlines")).is_err());
    }
}
