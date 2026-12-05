//! Groups: named sets of users. A group with `grants_admin` makes its members
//! administrators (the built-in "Administrators" group). A group with
//! `is_assignment` is an assignment group: tickets can be assigned to it. Groups can be mapped
//! to OIDC groups/roles, so membership follows the identity provider.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete as delete_route, get, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    auth::CurrentUser,
    error::{AppError, AppResult},
    users::{ensure_admin_remains, require_admin, User, USER_SELECT},
    AppState,
};

#[derive(Serialize, sqlx::FromRow)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub grants_admin: bool,
    /// Members may make personal API tokens (tokens.rs).
    pub grants_tokens: bool,
    /// Tickets can be assigned to this group.
    pub is_assignment: bool,
    /// For assignment groups: how a ticket given this group and no assignee
    /// is assigned to a member. See `auto_assign`.
    pub auto_assign: String,
    pub is_system: bool,
    pub created_at: String,
    pub member_count: i64,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Member {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub user: User,
    /// 'manual' or 'oidc:<provider id>'.
    pub source: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Mapping {
    pub id: i64,
    pub provider_id: i64,
    pub provider_name: String,
    pub oidc_group: String,
}

#[derive(Serialize)]
pub struct GroupDetail {
    #[serde(flatten)]
    pub group: Group,
    pub members: Vec<Member>,
    pub oidc_mappings: Vec<Mapping>,
}

const SELECT: &str =
    "SELECT g.id, g.name, g.description, g.grants_admin, g.grants_tokens, g.is_assignment, g.auto_assign, g.is_system, g.created_at,
    (SELECT COUNT(*) FROM group_members m WHERE m.group_id = g.id) AS member_count
    FROM groups g";

async fn detail(db: &SqlitePool, id: i64) -> AppResult<GroupDetail> {
    let group: Group = sqlx::query_as(&format!("{SELECT} WHERE g.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)?;
    let user_select = USER_SELECT.replace("FROM (SELECT", ", gm.source FROM (SELECT");
    let members = sqlx::query_as(&format!(
        "{user_select} JOIN group_members gm ON gm.user_id = u.id WHERE gm.group_id = ? ORDER BY u.username"
    ))
    .bind(id)
    .fetch_all(db)
    .await?;
    let oidc_mappings = sqlx::query_as(
        "SELECT m.id, m.provider_id, p.name AS provider_name, m.oidc_group
         FROM group_oidc_mappings m JOIN oidc_providers p ON p.id = m.provider_id
         WHERE m.group_id = ? ORDER BY p.name, m.oidc_group",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(GroupDetail { group, members, oidc_mappings })
}

fn unique_name(e: sqlx::Error, name: &str) -> AppError {
    match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => {
            AppError::Conflict(format!("a group named '{name}' already exists"))
        }
        e => e.into(),
    }
}

async fn list(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Vec<Group>>> {
    Ok(Json(sqlx::query_as(&format!("{SELECT} ORDER BY g.is_system DESC, g.name")).fetch_all(&state.db).await?))
}

/// GET /api/groups/{id}: admins also get members' sign-in details and the
/// group's OIDC mappings.
async fn get_one(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<serde_json::Value>> {
    let d = detail(&state.db, id).await?;
    let v = if me.is_admin {
        serde_json::to_value(d)
    } else {
        #[derive(Serialize)]
        struct PublicMember {
            #[serde(flatten)]
            user: crate::users::PublicUser,
            source: String,
        }
        #[derive(Serialize)]
        struct Public {
            #[serde(flatten)]
            group: Group,
            members: Vec<PublicMember>,
        }
        let members = d.members.into_iter().map(|m| PublicMember { user: m.user.into(), source: m.source }).collect();
        serde_json::to_value(Public { group: d.group, members })
    };
    Ok(Json(v.map_err(anyhow::Error::from)?))
}

#[derive(Deserialize)]
pub struct GroupInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub grants_admin: Option<bool>,
    pub grants_tokens: Option<bool>,
    pub is_assignment: Option<bool>,
    /// `off`, `round_robin` or `least_busy`.
    pub auto_assign: Option<String>,
}

const AUTO_ASSIGN: &[&str] = &["off", "round_robin", "least_busy"];

fn check_auto_assign(mode: &str) -> AppResult<()> {
    if AUTO_ASSIGN.contains(&mode) {
        Ok(())
    } else {
        Err(AppError::BadRequest("auto_assign must be off, round_robin or least_busy".into()))
    }
}

/// Auto-assign: if ticket `ticket` has an assignment group and no assignee,
/// and the group auto-assigns, assigns it to one of the group's active
/// members and returns who. `round_robin`: members take turns, in user id
/// order. `least_busy`: whoever has the fewest open tickets (not resolved
/// or closed); on a tie, whoever's turn it is. Nobody: the ticket stays
/// with the group.
pub async fn auto_assign(tx: &mut sqlx::SqliteConnection, ticket: i64) -> AppResult<Option<i64>> {
    let group: Option<(i64, String, Option<i64>)> = sqlx::query_as(
        "SELECT g.id, g.auto_assign, g.last_auto_assignee_id FROM tickets t JOIN groups g ON g.id = t.assignment_group_id
         WHERE t.id = ? AND t.assignee_id IS NULL AND g.is_assignment = 1 AND g.auto_assign != 'off'",
    )
    .bind(ticket)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((group, mode, last)) = group else { return Ok(None) };
    let members: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT u.id, (SELECT COUNT(*) FROM tickets o WHERE o.assignee_id = u.id AND o.status NOT IN ('resolved', 'closed'))
         FROM group_members m JOIN users u ON u.id = m.user_id
         WHERE m.group_id = ? AND u.is_active = 1 AND u.is_system = 0 ORDER BY u.id",
    )
    .bind(group)
    .fetch_all(&mut *tx)
    .await?;
    let Some(pick) = pick(&mode, &members, last) else { return Ok(None) };
    sqlx::query("UPDATE tickets SET assignee_id = ? WHERE id = ?").bind(pick).bind(ticket).execute(&mut *tx).await?;
    sqlx::query("UPDATE groups SET last_auto_assignee_id = ? WHERE id = ?")
        .bind(pick)
        .bind(group)
        .execute(&mut *tx)
        .await?;
    Ok(Some(pick))
}

/// Picks from `members` ((user id, open tickets), in user id order), whose
/// turn starts after `last`.
fn pick(mode: &str, members: &[(i64, i64)], last: Option<i64>) -> Option<i64> {
    // In turn order: those after `last` first, then from the start.
    let start = members.iter().position(|(id, _)| Some(*id) > last).unwrap_or(0);
    let mut turns = members[start..].iter().chain(&members[..start]);
    match mode {
        "round_robin" => turns.next().map(|(id, _)| *id),
        // min_by_key keeps the first of equal ones: the next in turn.
        "least_busy" => turns.min_by_key(|(_, open)| *open).map(|(id, _)| *id),
        _ => None,
    }
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<GroupInput>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    let name = req.name.as_deref().map(str::trim).unwrap_or_default();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    let auto = req.auto_assign.clone().unwrap_or_else(|| "off".into());
    check_auto_assign(&auto)?;
    let res = sqlx::query(
        "INSERT INTO groups (name, description, grants_admin, is_assignment, auto_assign, grants_tokens) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(name)
    .bind(req.description.unwrap_or_default().trim())
    .bind(req.grants_admin.unwrap_or(false))
    .bind(req.is_assignment.unwrap_or(false))
    .bind(&auto)
    .bind(req.grants_tokens.unwrap_or(false))
    .execute(&state.db)
    .await
    .map_err(|e| unique_name(e, name))?;
    Ok(Json(detail(&state.db, res.last_insert_rowid()).await?))
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<GroupInput>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    let current = detail(&state.db, id).await?.group;
    if current.is_system && req.grants_admin == Some(false) {
        return Err(AppError::BadRequest("the Administrators group always grants admin".into()));
    }
    let name = req.name.as_deref().map(str::trim).unwrap_or(&current.name).to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("name cannot be empty".into()));
    }
    let description = req.description.map(|d| d.trim().to_string()).unwrap_or(current.description);
    let auto = req.auto_assign.unwrap_or(current.auto_assign);
    check_auto_assign(&auto)?;
    let mut tx = state.db.begin().await?;
    // Turning is_assignment off leaves tickets already assigned to the group
    // as they are; it just can't be picked for tickets any more.
    sqlx::query(
        "UPDATE groups SET name = ?, description = ?, grants_admin = ?, is_assignment = ?, auto_assign = ?, grants_tokens = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(description)
    .bind(req.grants_admin.unwrap_or(current.grants_admin))
    .bind(req.is_assignment.unwrap_or(current.is_assignment))
    .bind(&auto)
    .bind(req.grants_tokens.unwrap_or(current.grants_tokens))
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| unique_name(e, &name))?;
    ensure_admin_remains(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(detail(&state.db, id).await?))
}

async fn delete(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<StatusCode> {
    require_admin(&me)?;
    if detail(&state.db, id).await?.group.is_system {
        return Err(AppError::BadRequest("built-in groups can't be deleted".into()));
    }
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM groups WHERE id = ?").bind(id).execute(&mut *tx).await?;
    ensure_admin_remains(&mut tx).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_member(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, user_id)): Path<(i64, i64)>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    detail(&state.db, id).await?;
    User::by_id(&state.db, user_id).await?.ok_or(AppError::NotFound)?;
    // Adding by hand turns an OIDC-synced membership into a manual one, so a
    // later sync won't remove it.
    sqlx::query(
        "INSERT INTO group_members (group_id, user_id, source) VALUES (?, ?, 'manual')
         ON CONFLICT(group_id, user_id) DO UPDATE SET source = 'manual'",
    )
    .bind(id)
    .bind(user_id)
    .execute(&state.db)
    .await?;
    Ok(Json(detail(&state.db, id).await?))
}

async fn remove_member(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, user_id)): Path<(i64, i64)>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM group_members WHERE group_id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    ensure_admin_remains(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(detail(&state.db, id).await?))
}

#[derive(Deserialize)]
pub struct MappingInput {
    pub provider_id: i64,
    pub oidc_group: String,
}

async fn add_mapping(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(req): Json<MappingInput>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    detail(&state.db, id).await?;
    let oidc_group = req.oidc_group.trim();
    if oidc_group.is_empty() {
        return Err(AppError::BadRequest("OIDC group is required".into()));
    }
    let res = sqlx::query("INSERT INTO group_oidc_mappings (group_id, provider_id, oidc_group) VALUES (?, ?, ?)")
        .bind(id)
        .bind(req.provider_id)
        .bind(oidc_group)
        .execute(&state.db)
        .await;
    match res {
        Ok(_) => {}
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(AppError::Conflict("that mapping already exists".into()))
        }
        Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => {
            return Err(AppError::BadRequest("unknown OIDC provider".into()))
        }
        Err(e) => return Err(e.into()),
    }
    Ok(Json(detail(&state.db, id).await?))
}

/// Removing a mapping leaves existing memberships alone; they are cleaned up
/// the next time each user signs in through that provider.
async fn remove_mapping(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, mapping_id)): Path<(i64, i64)>,
) -> AppResult<Json<GroupDetail>> {
    require_admin(&me)?;
    sqlx::query("DELETE FROM group_oidc_mappings WHERE id = ? AND group_id = ?")
        .bind(mapping_id)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Json(detail(&state.db, id).await?))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).patch(update).delete(delete))
        .route("/{id}/members/{user_id}", put(add_member).delete(remove_member))
        .route("/{id}/oidc-mappings", post(add_mapping))
        .route("/{id}/oidc-mappings/{mapping_id}", delete_route(remove_mapping))
}

#[cfg(test)]
mod auto_assign_tests {
    use super::*;

    #[test]
    fn round_robin_takes_turns() {
        let m = [(2, 5), (4, 0), (7, 1)];
        assert_eq!(pick("round_robin", &m, None), Some(2));
        assert_eq!(pick("round_robin", &m, Some(2)), Some(4));
        assert_eq!(pick("round_robin", &m, Some(7)), Some(2));
        // The last assignee left the group: carry on after their id.
        assert_eq!(pick("round_robin", &m, Some(5)), Some(7));
        assert_eq!(pick("round_robin", &[], None), None);
    }

    #[test]
    fn least_busy_picks_the_fewest_open_and_takes_turns_on_ties() {
        assert_eq!(pick("least_busy", &[(2, 5), (4, 0), (7, 1)], None), Some(4));
        let tie = [(2, 1), (4, 1), (7, 1)];
        assert_eq!(pick("least_busy", &tie, None), Some(2));
        assert_eq!(pick("least_busy", &tie, Some(2)), Some(4));
        assert_eq!(pick("least_busy", &tie, Some(7)), Some(2));
        assert_eq!(pick("off", &tie, None), None);
    }

    #[tokio::test]
    async fn assigns_active_members_only() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        for (name, active) in [("ann", 1), ("bob", 0), ("cat", 1)] {
            sqlx::query("INSERT INTO users (username, is_active) VALUES (?, ?)")
                .bind(name)
                .bind(active)
                .execute(&db)
                .await
                .unwrap();
        }
        let ids: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM users WHERE is_system = 0 ORDER BY id").fetch_all(&db).await.unwrap();
        let g = sqlx::query("INSERT INTO groups (name, is_assignment, auto_assign) VALUES ('Desk', 1, 'round_robin')")
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        for u in &ids {
            sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES (?, ?)")
                .bind(g)
                .bind(u)
                .execute(&db)
                .await
                .unwrap();
        }
        let mut tx = db.begin().await.unwrap();
        let mut got = Vec::new();
        for _ in 0..3 {
            let t = sqlx::query("INSERT INTO tickets (title, created_by, assignment_group_id) VALUES ('t', ?, ?)")
                .bind(ids[0])
                .bind(g)
                .execute(&mut *tx)
                .await
                .unwrap()
                .last_insert_rowid();
            got.push(auto_assign(&mut tx, t).await.unwrap());
        }
        // bob is deactivated, so ann and cat take turns.
        assert_eq!(got, vec![Some(ids[0]), Some(ids[2]), Some(ids[0])]);
        // A ticket that already has an assignee is left alone.
        let t = sqlx::query(
            "INSERT INTO tickets (title, created_by, assignment_group_id, assignee_id) VALUES ('t', ?, ?, ?)",
        )
        .bind(ids[0])
        .bind(g)
        .bind(ids[0])
        .execute(&mut *tx)
        .await
        .unwrap()
        .last_insert_rowid();
        assert_eq!(auto_assign(&mut tx, t).await.unwrap(), None);
    }
}
