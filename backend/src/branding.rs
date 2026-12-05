//! Personalisation: the instance's title, shown in the browser tab and the
//! top-left of the app, so environments (production, non-production, ...)
//! are easy to tell apart. Admins set it in Settings; `ONETICKET_TITLE` in
//! the environment overrides it (and locks it in Settings), so an instance
//! keeps its own title even when its database is a copy of another one's.

use axum::{extract::State, routing::get, Json, Router};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::require_admin,
    AppState,
};

pub const DEFAULT_TITLE: &str = "OneTicket";
const MAX_TITLE: usize = 60;

#[derive(Serialize)]
pub struct Branding {
    /// The title to show.
    pub title: String,
    /// The title saved in Settings (None: the default).
    pub saved_title: Option<String>,
    pub default_title: &'static str,
    /// Set by ONETICKET_TITLE, so it can't be changed in Settings.
    pub locked: bool,
}

async fn load(state: &AppState) -> AppResult<Branding> {
    let saved: Option<String> =
        sqlx::query_scalar("SELECT title FROM branding WHERE id = 1").fetch_one(&state.db).await?;
    let env = state.config.title.clone();
    Ok(Branding {
        title: env.clone().or_else(|| saved.clone()).unwrap_or_else(|| DEFAULT_TITLE.into()),
        saved_title: saved,
        default_title: DEFAULT_TITLE,
        locked: env.is_some(),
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

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_branding).put(put_branding))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_titles() {
        assert_eq!(clean_title(Some("  OneTicket (non-prod) ")).unwrap(), Some("OneTicket (non-prod)".into()));
        assert_eq!(clean_title(Some("   ")).unwrap(), None);
        assert_eq!(clean_title(None).unwrap(), None);
        assert!(clean_title(Some(&"x".repeat(MAX_TITLE + 1))).is_err());
        assert!(clean_title(Some("two\nlines")).is_err());
    }
}
