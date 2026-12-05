//! Ticket priority (P1 highest to P4 lowest) from two fields on every
//! ticket, *impact* (users affected) and *degradation* (how badly), through
//! a matrix an admin sets in Settings (migration 0031). The mode says
//! whether the priority always follows the matrix (`automatic`) or whoever
//! works the ticket can still change it (`suggested`).

use axum::{extract::State, routing::get, Json, Router};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::require_admin,
    AppState,
};

/// Users affected, fewest first.
pub const IMPACTS: [&str; 4] = ["one", "team", "site", "everyone"];
/// How badly, mildest first.
pub const DEGRADATIONS: [&str; 4] = ["minor", "degraded", "partial", "down"];
pub const MODES: [&str; 2] = ["automatic", "suggested"];

pub fn check_impact(v: &str) -> AppResult<()> {
    IMPACTS.contains(&v).then_some(()).ok_or_else(|| {
        AppError::BadRequest(format!("users affected must be one of {}", IMPACTS.join(", ")))
    })
}

pub fn check_degradation(v: &str) -> AppResult<()> {
    DEGRADATIONS.contains(&v).then_some(()).ok_or_else(|| {
        AppError::BadRequest(format!("degradation must be one of {}", DEGRADATIONS.join(", ")))
    })
}

pub fn check_priority(p: i64) -> AppResult<()> {
    (1..=4).contains(&p).then_some(()).ok_or_else(|| AppError::BadRequest("priority must be 1 to 4 (P1 to P4)".into()))
}

pub async fn mode(db: impl sqlx::SqliteExecutor<'_>) -> AppResult<String> {
    Ok(sqlx::query_scalar("SELECT priority_mode FROM ticket_settings WHERE id = 1").fetch_one(db).await?)
}

/// The matrix's priority for this pair.
pub async fn lookup(db: impl sqlx::SqliteExecutor<'_>, impact: &str, degradation: &str) -> AppResult<i64> {
    Ok(sqlx::query_scalar("SELECT priority FROM priority_matrix WHERE impact = ? AND degradation = ?")
        .bind(impact)
        .bind(degradation)
        .fetch_one(db)
        .await?)
}

/// The priority a ticket gets: the one asked for, in suggested mode, or else
/// the matrix's. In automatic mode, asking for another priority than the
/// matrix gives is refused.
pub async fn decide(
    db: &sqlx::SqlitePool,
    impact: &str,
    degradation: &str,
    asked: Option<i64>,
) -> AppResult<i64> {
    let from_matrix = lookup(db, impact, degradation).await?;
    let Some(p) = asked else { return Ok(from_matrix) };
    check_priority(p)?;
    if p != from_matrix && mode(db).await? == "automatic" {
        return Err(AppError::BadRequest(format!(
            "the priority follows the matrix (P{from_matrix} here): change users affected or degradation instead"
        )));
    }
    Ok(p)
}

#[derive(Serialize, Deserialize, sqlx::FromRow, Clone, Debug, PartialEq)]
pub struct Cell {
    pub impact: String,
    pub degradation: String,
    pub priority: i64,
}

#[derive(Serialize, Deserialize)]
pub struct Settings {
    pub mode: String,
    /// All 16 pairs.
    pub matrix: Vec<Cell>,
}

async fn load(db: &sqlx::SqlitePool) -> AppResult<Settings> {
    Ok(Settings {
        mode: mode(db).await?,
        matrix: sqlx::query_as("SELECT impact, degradation, priority FROM priority_matrix").fetch_all(db).await?,
    })
}

/// GET /api/priority: anyone signed in (ticket pages need the mode and
/// the matrix).
async fn get_settings(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Settings>> {
    Ok(Json(load(&state.db).await?))
}

/// PUT /api/priority (admin). In automatic mode, every ticket that isn't
/// closed is brought in line with the matrix.
async fn put_settings(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<Settings>,
) -> AppResult<Json<Settings>> {
    require_admin(&me)?;
    if !MODES.contains(&req.mode.as_str()) {
        return Err(AppError::BadRequest("mode must be automatic or suggested".into()));
    }
    for c in &req.matrix {
        check_impact(&c.impact)?;
        check_degradation(&c.degradation)?;
        check_priority(c.priority)?;
    }
    let mut tx = state.db.begin().await?;
    crate::audit::set(&mut tx, crate::audit::Actor::User(me.id)).await?;
    crate::audit::push_label(&mut tx, "Priority matrix").await?;
    sqlx::query("UPDATE ticket_settings SET priority_mode = ? WHERE id = 1").bind(&req.mode).execute(&mut *tx).await?;
    for c in &req.matrix {
        sqlx::query("UPDATE priority_matrix SET priority = ? WHERE impact = ? AND degradation = ?")
            .bind(c.priority)
            .bind(&c.impact)
            .bind(&c.degradation)
            .execute(&mut *tx)
            .await?;
    }
    let changed = if req.mode == "automatic" { follow_matrix(&mut tx).await? } else { 0 };
    crate::audit::clear(&mut tx).await?;
    tx.commit().await?;
    if changed > 0 {
        state.live.tickets_changed();
    }
    Ok(Json(load(&state.db).await?))
}

/// Sets every ticket that isn't closed to the matrix's priority. Returns how
/// many changed.
async fn follow_matrix(tx: &mut sqlx::SqliteConnection) -> AppResult<u64> {
    const MATRIX: &str = "(SELECT m.priority FROM priority_matrix m
                           WHERE m.impact = tickets.impact AND m.degradation = tickets.degradation)";
    let r = sqlx::query(&format!(
        "UPDATE tickets SET priority = {MATRIX}, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE status != 'closed' AND priority != {MATRIX}"
    ))
    .execute(&mut *tx)
    .await?;
    Ok(r.rows_affected())
}

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_settings).put(put_settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn db() -> sqlx::SqlitePool {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        db
    }

    #[tokio::test]
    async fn default_matrix_and_mode() {
        let db = db().await;
        assert_eq!(mode(&db).await.unwrap(), "suggested");
        assert_eq!(lookup(&db, "one", "minor").await.unwrap(), 4);
        assert_eq!(lookup(&db, "team", "down").await.unwrap(), 2);
        assert_eq!(lookup(&db, "everyone", "down").await.unwrap(), 1);
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM priority_matrix").fetch_one(&db).await.unwrap();
        assert_eq!(n, 16);
    }

    #[tokio::test]
    async fn decide_follows_the_mode() {
        let db = db().await;
        // Suggested: the matrix, unless someone picks another priority.
        assert_eq!(decide(&db, "site", "down", None).await.unwrap(), 1);
        assert_eq!(decide(&db, "site", "down", Some(3)).await.unwrap(), 3);
        assert!(decide(&db, "site", "down", Some(5)).await.is_err());
        // Automatic: only the matrix's own priority is accepted.
        sqlx::query("UPDATE ticket_settings SET priority_mode = 'automatic'").execute(&db).await.unwrap();
        assert_eq!(decide(&db, "site", "down", Some(1)).await.unwrap(), 1);
        assert!(decide(&db, "site", "down", Some(3)).await.is_err());
    }

    #[tokio::test]
    async fn follow_matrix_fixes_open_tickets_only() {
        let db = db().await;
        let open = sqlx::query("INSERT INTO tickets (title, impact, degradation, priority) VALUES ('a', 'site', 'down', 4)")
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        let closed = sqlx::query(
            "INSERT INTO tickets (title, impact, degradation, priority, status) VALUES ('b', 'site', 'down', 4, 'closed')",
        )
        .execute(&db)
        .await
        .unwrap()
        .last_insert_rowid();
        let mut conn = db.acquire().await.unwrap();
        assert_eq!(follow_matrix(&mut conn).await.unwrap(), 1);
        drop(conn);
        let p = |id: i64| {
            let db = db.clone();
            async move { sqlx::query_scalar::<_, i64>("SELECT priority FROM tickets WHERE id = ?").bind(id).fetch_one(&db).await.unwrap() }
        };
        assert_eq!(p(open).await, 1);
        assert_eq!(p(closed).await, 4);
    }
}
