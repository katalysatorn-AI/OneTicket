//! The service portal: a simpler app, on its own port (PORTAL_PORT), where
//! users raise tickets from a catalogue of forms ("canned tickets") that
//! admins set up, and follow their own tickets.
//!
//! Portal users are ordinary users (local or OIDC) signed in with the
//! portal's own session cookie. Every user is also a contact (migration
//! 0038): their tickets name that contact. A form can be limited to members
//! of some groups; the general request is open to everyone.
//!
//! The portal's server only serves the routes in `router()` (plus sign-in
//! and branding), never the staff API. Admins manage forms through
//! `admin_router()` on the staff API (`/api/portal-forms`).

use std::collections::HashMap;

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::CurrentUser,
    cis,
    error::{AppError, AppResult},
    tickets::{self, format_id, parse_id, CreateTicket, Origin},
    users::{require_admin, User},
    AppState,
};

pub const KINDS: &[&str] = &["text", "textarea", "choice", "date", "user", "ci"];

// ---------------------------------------------------------------- forms

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Variable {
    /// For {{key}} in the templates.
    pub key: String,
    pub label: String,
    /// text, textarea, choice, date, user or ci.
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    /// For choice.
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub help: String,
}

/// A form as the portal shows it.
#[derive(Serialize)]
pub struct PortalForm {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub category: String,
    pub variables: Vec<Variable>,
}

/// A form as admins edit it.
#[derive(Serialize, Deserialize)]
pub struct FormInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: String,
    pub title_template: String,
    #[serde(default)]
    pub description_template: String,
    #[serde(default)]
    pub note_template: String,
    /// None: the default assignment group.
    pub assignment_group_id: Option<i64>,
    #[serde(default = "default_impact")]
    pub impact: String,
    #[serde(default = "default_degradation")]
    pub degradation: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub position: i64,
    /// Who may use it: members of any of these groups; empty for everyone.
    #[serde(default)]
    pub group_ids: Vec<i64>,
    /// CIs every ticket from it gets ("CI00001").
    #[serde(default)]
    pub ci_ids: Vec<String>,
    #[serde(default)]
    pub variables: Vec<Variable>,
}

fn default_impact() -> String {
    "one".into()
}
fn default_degradation() -> String {
    "minor".into()
}
fn yes() -> bool {
    true
}

#[derive(Serialize)]
pub struct AdminForm {
    pub id: i64,
    #[serde(flatten)]
    pub form: FormInput,
    /// Names for the group and CI ids, for showing them.
    pub groups: Vec<(i64, String)>,
    pub cis: Vec<(String, String)>,
    pub ticket_count: i64,
}

#[derive(sqlx::FromRow)]
struct FormRow {
    id: i64,
    name: String,
    description: String,
    category: String,
    title_template: String,
    description_template: String,
    note_template: String,
    assignment_group_id: Option<i64>,
    impact: String,
    degradation: String,
    enabled: bool,
    position: i64,
}

const FORM_SELECT: &str = "SELECT id, name, description, category, title_template, description_template, note_template,
    assignment_group_id, impact, degradation, enabled, position FROM portal_forms";

async fn variables(db: &sqlx::SqlitePool, form: i64) -> AppResult<Vec<Variable>> {
    let rows: Vec<(String, String, String, bool, String, String)> = sqlx::query_as(
        "SELECT key, label, kind, required, options, help FROM portal_form_variables WHERE form_id = ? ORDER BY position, id",
    )
    .bind(form)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(key, label, kind, required, options, help)| Variable {
            key,
            label,
            kind,
            required,
            options: serde_json::from_str(&options).unwrap_or_default(),
            help,
        })
        .collect())
}

async fn load_admin(db: &sqlx::SqlitePool, r: FormRow) -> AppResult<AdminForm> {
    let groups: Vec<(i64, String)> = sqlx::query_as(
        "SELECT g.id, g.name FROM portal_form_groups fg JOIN groups g ON g.id = fg.group_id WHERE fg.form_id = ? ORDER BY g.name",
    )
    .bind(r.id)
    .fetch_all(db)
    .await?;
    let cis: Vec<(i64, String)> = sqlx::query_as(
        "SELECT c.id, c.name FROM portal_form_cis fc JOIN cis c ON c.id = fc.ci_id WHERE fc.form_id = ? ORDER BY fc.position",
    )
    .bind(r.id)
    .fetch_all(db)
    .await?;
    let ticket_count = sqlx::query_scalar("SELECT COUNT(*) FROM tickets WHERE portal_form_id = ?").bind(r.id).fetch_one(db).await?;
    Ok(AdminForm {
        id: r.id,
        form: FormInput {
            name: r.name,
            description: r.description,
            category: r.category,
            title_template: r.title_template,
            description_template: r.description_template,
            note_template: r.note_template,
            assignment_group_id: r.assignment_group_id,
            impact: r.impact,
            degradation: r.degradation,
            enabled: r.enabled,
            position: r.position,
            group_ids: groups.iter().map(|g| g.0).collect(),
            ci_ids: cis.iter().map(|c| cis::format_id(c.0)).collect(),
            variables: variables(db, r.id).await?,
        },
        groups,
        cis: cis.into_iter().map(|(id, name)| (cis::format_id(id), name)).collect(),
        ticket_count,
    })
}

/// Checks a variable's key and settings.
fn check_variable(v: &Variable) -> AppResult<()> {
    let key_ok = !v.key.is_empty()
        && v.key.len() <= 40
        && v.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && v.key != "requester";
    if !key_ok {
        return Err(AppError::BadRequest(format!(
            "variable key \"{}\" must be letters, digits and _ (and not \"requester\")",
            v.key
        )));
    }
    if v.label.trim().is_empty() {
        return Err(AppError::BadRequest(format!("variable {} needs a label", v.key)));
    }
    if !KINDS.contains(&v.kind.as_str()) {
        return Err(AppError::BadRequest(format!("variable kind must be one of {}", KINDS.join(", "))));
    }
    if v.kind == "choice" && v.options.iter().all(|o| o.trim().is_empty()) {
        return Err(AppError::BadRequest(format!("choice variable {} needs options", v.key)));
    }
    Ok(())
}

async fn save_form(state: &AppState, me: &User, id: Option<i64>, f: FormInput) -> AppResult<i64> {
    require_admin(me)?;
    let name = f.name.trim();
    if name.is_empty() || f.title_template.trim().is_empty() {
        return Err(AppError::BadRequest("a form needs a name and a title template".into()));
    }
    crate::priority::check_impact(&f.impact)?;
    crate::priority::check_degradation(&f.degradation)?;
    let mut keys = std::collections::HashSet::new();
    for v in &f.variables {
        check_variable(v)?;
        if !keys.insert(v.key.as_str()) {
            return Err(AppError::BadRequest(format!("variable key {} is used twice", v.key)));
        }
    }
    if let Some(g) = f.assignment_group_id {
        tickets::check_assignment(&state.db, Some(g), None, None).await?;
    }
    let mut ci_ids = Vec::new();
    for c in &f.ci_ids {
        ci_ids.push(cis::parse_id(c).ok_or_else(|| AppError::BadRequest(format!("bad CI id {c}")))?);
    }

    let mut tx = state.db.begin().await?;
    let id = match id {
        Some(id) => {
            let done = sqlx::query(
                "UPDATE portal_forms SET name = ?, description = ?, category = ?, title_template = ?,
                   description_template = ?, note_template = ?, assignment_group_id = ?, impact = ?,
                   degradation = ?, enabled = ?, position = ? WHERE id = ?",
            )
            .bind(name)
            .bind(f.description.trim())
            .bind(f.category.trim())
            .bind(f.title_template.trim())
            .bind(&f.description_template)
            .bind(&f.note_template)
            .bind(f.assignment_group_id)
            .bind(&f.impact)
            .bind(&f.degradation)
            .bind(f.enabled)
            .bind(f.position)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            if done.rows_affected() == 0 {
                return Err(AppError::NotFound);
            }
            for t in ["portal_form_groups", "portal_form_cis", "portal_form_variables"] {
                sqlx::query(&format!("DELETE FROM {t} WHERE form_id = ?")).bind(id).execute(&mut *tx).await?;
            }
            id
        }
        None => sqlx::query(
            "INSERT INTO portal_forms (name, description, category, title_template, description_template,
               note_template, assignment_group_id, impact, degradation, enabled, position)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(name)
        .bind(f.description.trim())
        .bind(f.category.trim())
        .bind(f.title_template.trim())
        .bind(&f.description_template)
        .bind(&f.note_template)
        .bind(f.assignment_group_id)
        .bind(&f.impact)
        .bind(&f.degradation)
        .bind(f.enabled)
        .bind(f.position)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid(),
    };
    for g in &f.group_ids {
        sqlx::query("INSERT OR IGNORE INTO portal_form_groups (form_id, group_id) SELECT ?, id FROM groups WHERE id = ?")
            .bind(id)
            .bind(g)
            .execute(&mut *tx)
            .await?;
    }
    for (i, c) in ci_ids.iter().enumerate() {
        sqlx::query("INSERT OR IGNORE INTO portal_form_cis (form_id, ci_id, position) SELECT ?, id, ? FROM cis WHERE id = ?")
            .bind(id)
            .bind(i as i64)
            .bind(c)
            .execute(&mut *tx)
            .await?;
    }
    for (i, v) in f.variables.iter().enumerate() {
        let options: Vec<&str> = v.options.iter().map(|o| o.trim()).filter(|o| !o.is_empty()).collect();
        sqlx::query(
            "INSERT INTO portal_form_variables (form_id, key, label, kind, required, options, help, position)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(&v.key)
        .bind(v.label.trim())
        .bind(&v.kind)
        .bind(v.required)
        .bind(serde_json::to_string(&options).unwrap_or_else(|_| "[]".into()))
        .bind(v.help.trim())
        .bind(i as i64)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(id)
}

async fn admin_one(db: &sqlx::SqlitePool, id: i64) -> AppResult<AdminForm> {
    let r: FormRow =
        sqlx::query_as(&format!("{FORM_SELECT} WHERE id = ?")).bind(id).fetch_optional(db).await?.ok_or(AppError::NotFound)?;
    load_admin(db, r).await
}

/// GET /api/portal-forms (admin)
async fn admin_list(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<AdminForm>>> {
    require_admin(&me)?;
    let rows: Vec<FormRow> =
        sqlx::query_as(&format!("{FORM_SELECT} ORDER BY position, name COLLATE NOCASE")).fetch_all(&state.db).await?;
    let mut out = Vec::new();
    for r in rows {
        out.push(load_admin(&state.db, r).await?);
    }
    Ok(Json(out))
}

async fn admin_get(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<Json<AdminForm>> {
    require_admin(&me)?;
    Ok(Json(admin_one(&state.db, id).await?))
}

async fn admin_create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(f): Json<FormInput>,
) -> AppResult<Json<AdminForm>> {
    let id = save_form(&state, &me, None, f).await?;
    Ok(Json(admin_one(&state.db, id).await?))
}

async fn admin_update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
    Json(f): Json<FormInput>,
) -> AppResult<Json<AdminForm>> {
    save_form(&state, &me, Some(id), f).await?;
    Ok(Json(admin_one(&state.db, id).await?))
}

async fn admin_delete(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<i64>) -> AppResult<()> {
    require_admin(&me)?;
    let done = sqlx::query("DELETE FROM portal_forms WHERE id = ?").bind(id).execute(&state.db).await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Info {
    /// PORTAL_PUBLIC_URL, if set.
    pub url: Option<String>,
    /// The portal's port inside the container; None if it is turned off.
    pub port: Option<u16>,
}

/// GET /api/portal-forms/info: where the portal is, for a link (admins) and
/// to say whether public note emails carry access links (any staff user).
async fn info(State(state): State<AppState>, _u: CurrentUser) -> AppResult<Json<Info>> {
    Ok(Json(Info { url: state.config.portal_public_url.clone(), port: state.config.portal_port }))
}

/// Staff API: `/api/portal-forms`.
pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/", get(admin_list).post(admin_create))
        .route("/info", get(info))
        .route("/{id}", get(admin_get).put(admin_update).delete(admin_delete))
}

// --------------------------------------------------------------- portal

/// SQL: forms user `?` may use (enabled; no groups, or a member of one).
const USABLE: &str = "f.enabled AND (NOT EXISTS (SELECT 1 FROM portal_form_groups fg WHERE fg.form_id = f.id)
    OR EXISTS (SELECT 1 FROM portal_form_groups fg JOIN group_members m ON m.group_id = fg.group_id
               WHERE fg.form_id = f.id AND m.user_id = ?1))";

/// GET /api/portal/forms: the catalogue for this user.
async fn forms(State(state): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<Vec<PortalForm>>> {
    let rows: Vec<(i64, String, String, String)> = sqlx::query_as(&format!(
        "SELECT f.id, f.name, f.description, f.category FROM portal_forms f WHERE {USABLE}
         ORDER BY f.category COLLATE NOCASE, f.position, f.name COLLATE NOCASE"
    ))
    .bind(me.id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (id, name, description, category) in rows {
        out.push(PortalForm { id, name, description, category, variables: variables(&state.db, id).await? });
    }
    Ok(Json(out))
}

/// Fills {{key}} placeholders (spaces inside the braces allowed). Unknown
/// keys are left as they are.
pub fn fill(template: &str, values: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let key = after[..end].trim();
                match values.get(key) {
                    Some(v) => out.push_str(v),
                    None => out.push_str(&rest[start..start + 2 + end + 2]),
                }
                rest = &after[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// A variable's value as text, checked against its kind. User and CI values
/// are ids, looked up by the caller; here they pass through.
pub fn check_value(v: &Variable, raw: Option<&str>) -> AppResult<Option<String>> {
    let value = raw.map(str::trim).filter(|s| !s.is_empty());
    let Some(value) = value else {
        if v.required {
            return Err(AppError::BadRequest(format!("{} is required", v.label)));
        }
        return Ok(None);
    };
    let max = if v.kind == "textarea" { 10_000 } else { 500 };
    if value.chars().count() > max {
        return Err(AppError::BadRequest(format!("{} is too long", v.label)));
    }
    match v.kind.as_str() {
        "choice" if !v.options.iter().any(|o| o == value) => {
            Err(AppError::BadRequest(format!("{} must be one of {}", v.label, v.options.join(", "))))
        }
        "date" if chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_err() => {
            Err(AppError::BadRequest(format!("{} must be a date (YYYY-MM-DD)", v.label)))
        }
        _ => Ok(Some(value.to_string())),
    }
}

#[derive(Deserialize)]
pub struct NewRequest {
    /// The form; left out for the general request.
    pub form_id: Option<i64>,
    /// Variable values by key (form), as text; user variables are user ids
    /// and CI variables CI ids ("CI00001").
    #[serde(default)]
    pub values: HashMap<String, serde_json::Value>,
    /// General request only.
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub impact: Option<String>,
    pub degradation: Option<String>,
}

#[derive(Serialize)]
pub struct Created {
    pub id: String,
}

/// POST /api/portal/tickets: raises a ticket from a form, or the general
/// request.
async fn raise(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<NewRequest>,
) -> AppResult<Json<Created>> {
    let contact = crate::contacts::of_user(&state.db, me.id).await?;
    let requester = me.display_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| me.username.clone());
    let base = CreateTicket {
        title: String::new(),
        impact: None,
        degradation: None,
        priority: None,
        description: String::new(),
        parent_id: None,
        assignee_id: None,
        assignment_group_id: None,
        contact_ids: vec![contact],
        ci_ids: vec![],
    };
    let Some(form_id) = req.form_id else {
        // The general request: open to everyone.
        if req.title.trim().is_empty() {
            return Err(AppError::BadRequest("a short description is required".into()));
        }
        if req.title.chars().count() > 200 {
            return Err(AppError::BadRequest("the short description is too long".into()));
        }
        let ticket = CreateTicket {
            title: req.title.trim().to_string(),
            description: req.description,
            impact: Some(req.impact.unwrap_or_else(default_impact)),
            degradation: Some(req.degradation.unwrap_or_else(default_degradation)),
            ..base
        };
        let id = tickets::create_ticket(&state, &me, ticket, Origin::Portal { form: None, note: String::new() }).await?;
        return Ok(Json(Created { id: format_id(id) }));
    };

    let form: FormRow = sqlx::query_as(&format!("{FORM_SELECT} f WHERE f.id = ?2 AND {USABLE}"))
        .bind(me.id)
        .bind(form_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let mut values: HashMap<String, String> = HashMap::from([("requester".to_string(), requester)]);
    let mut ci_ids: Vec<String> = sqlx::query_scalar::<_, i64>(
        "SELECT ci_id FROM portal_form_cis fc JOIN cis c ON c.id = fc.ci_id
         WHERE fc.form_id = ? AND c.status != 'retired' ORDER BY fc.position",
    )
    .bind(form_id)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(cis::format_id)
    .collect();
    for v in variables(&state.db, form_id).await? {
        let raw = req.values.get(&v.key).map(|j| match j {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Null => String::new(),
            other => other.to_string(),
        });
        let Some(value) = check_value(&v, raw.as_deref())? else {
            values.insert(v.key, String::new());
            continue;
        };
        let shown = match v.kind.as_str() {
            "user" => {
                let id: i64 = value.parse().map_err(|_| AppError::BadRequest(format!("{}: pick a person", v.label)))?;
                sqlx::query_scalar("SELECT COALESCE(NULLIF(display_name, ''), username) FROM users WHERE id = ? AND is_active AND NOT is_system")
                    .bind(id)
                    .fetch_optional(&state.db)
                    .await?
                    .ok_or_else(|| AppError::BadRequest(format!("{}: no such person", v.label)))?
            }
            "ci" => {
                let id = cis::parse_id(&value).ok_or_else(|| AppError::BadRequest(format!("{}: pick a Configuration Item", v.label)))?;
                let name: String = sqlx::query_scalar("SELECT name FROM cis WHERE id = ? AND status != 'retired'")
                    .bind(id)
                    .fetch_optional(&state.db)
                    .await?
                    .ok_or_else(|| AppError::BadRequest(format!("{}: no such Configuration Item", v.label)))?;
                let cid = cis::format_id(id);
                if !ci_ids.contains(&cid) {
                    ci_ids.push(cid);
                }
                name
            }
            _ => value,
        };
        values.insert(v.key, shown);
    }
    let title: String = fill(&form.title_template, &values).trim().chars().take(200).collect();
    let ticket = CreateTicket {
        title: if title.is_empty() { form.name.clone() } else { title },
        description: fill(&form.description_template, &values),
        impact: Some(form.impact),
        degradation: Some(form.degradation),
        assignment_group_id: form.assignment_group_id.map(Some),
        ci_ids,
        ..base
    };
    let note = fill(&form.note_template, &values);
    let id = tickets::create_ticket(&state, &me, ticket, Origin::Portal { form: Some(form_id), note }).await?;
    Ok(Json(Created { id: format_id(id) }))
}

/// SQL: tickets user `?1` raised or is a contact on.
const MINE: &str = "(t.created_by = ?1 OR EXISTS (SELECT 1 FROM ticket_contacts tc JOIN contacts c ON c.id = tc.contact_id
                     WHERE tc.ticket_id = t.id AND c.user_id = ?1))";

#[derive(Serialize, sqlx::FromRow)]
pub struct MyTicket {
    pub id: String,
    pub title: String,
    pub status: String,
    pub form: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub struct MineQuery {
    /// open (not resolved or closed), done, or all (default).
    pub show: Option<String>,
}

/// GET /api/portal/tickets: this user's tickets, newest first (500 at most).
async fn mine(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<MineQuery>,
) -> AppResult<Json<Vec<MyTicket>>> {
    let filter = match q.show.as_deref() {
        Some("open") => " AND t.status NOT IN ('resolved', 'closed')",
        Some("done") => " AND t.status IN ('resolved', 'closed')",
        _ => "",
    };
    let rows: Vec<(i64, String, String, Option<String>, String, String)> = sqlx::query_as(&format!(
        "SELECT t.id, t.title, t.status, f.name, t.created_at, t.updated_at FROM tickets t
         LEFT JOIN portal_forms f ON f.id = t.portal_form_id
         WHERE {MINE}{filter} ORDER BY t.updated_at DESC, t.id DESC LIMIT 500"
    ))
    .bind(me.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, title, status, form, created_at, updated_at)| MyTicket {
                id: format_id(id),
                title,
                status,
                form,
                created_at,
                updated_at,
            })
            .collect(),
    ))
}

#[derive(Serialize)]
pub struct PortalNote {
    pub id: i64,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
    /// Written by this user.
    pub mine: bool,
    pub files: Vec<crate::attachments::FileRef>,
}

#[derive(Serialize)]
pub struct PortalTicket {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub form: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub resolved_at: Option<String>,
    pub due_at: Option<String>,
    /// Public notes only, oldest first.
    pub notes: Vec<PortalNote>,
}

async fn my_ticket_id(state: &AppState, me: &User, id: &str) -> AppResult<i64> {
    let id = parse_id(id).ok_or(AppError::NotFound)?;
    let ok: bool = sqlx::query_scalar(&format!("SELECT EXISTS (SELECT 1 FROM tickets t WHERE t.id = ?2 AND {MINE})"))
        .bind(me.id)
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    // Someone else's ticket looks the same as no ticket.
    if !ok {
        return Err(AppError::NotFound);
    }
    Ok(id)
}

/// GET /api/portal/tickets/{id}: one of this user's tickets, with its
/// public notes.
async fn one(State(state): State<AppState>, CurrentUser(me): CurrentUser, Path(id): Path<String>) -> AppResult<Json<PortalTicket>> {
    let id = my_ticket_id(&state, &me, &id).await?;
    type Row = (String, String, String, Option<String>, String, String, Option<String>, Option<String>);
    let (title, description, status, form, created_at, updated_at, resolved_at, due_at): Row = sqlx::query_as(
        "SELECT t.title, t.description, t.status, f.name, t.created_at, t.updated_at, t.resolved_at, t.due_at
         FROM tickets t LEFT JOIN portal_forms f ON f.id = t.portal_form_id WHERE t.id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    let notes: Vec<(i64, Option<String>, String, String, bool)> = sqlx::query_as(
        "SELECT n.id, COALESCE(NULLIF(u.display_name, ''), u.username, n.author_label), n.body, n.created_at, n.author_id IS ?
         FROM ticket_notes n LEFT JOIN users u ON u.id = n.author_id
         WHERE n.ticket_id = ? AND n.is_public ORDER BY n.id",
    )
    .bind(me.id)
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let mut files = crate::attachments::public_by_note(&state.db, id).await?;
    Ok(Json(PortalTicket {
        id: format_id(id),
        title,
        description,
        status,
        form,
        created_at,
        updated_at,
        resolved_at,
        due_at,
        notes: notes
            .into_iter()
            .map(|(nid, author, body, created_at, mine)| PortalNote {
                id: nid,
                author,
                body,
                created_at,
                mine,
                files: files.remove(&nid).unwrap_or_default(),
            })
            .collect(),
    }))
}

#[derive(Deserialize)]
pub struct Reply {
    pub body: String,
    /// Files this user uploaded to the ticket for the reply.
    #[serde(default)]
    pub attachment_ids: Vec<i64>,
}

/// POST /api/portal/tickets/{id}/notes: a reply from the requester. It is a
/// public note (staff and the portal see it), not emailed. Its files are
/// uploaded first (`upload`) and named in `attachment_ids`.
async fn reply(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<Reply>,
) -> AppResult<Json<PortalTicket>> {
    let tid = my_ticket_id(&state, &me, &id).await?;
    tickets::ensure_not_closed(&state.db, tid).await?;
    let body = req.body.trim();
    if body.is_empty() {
        return Err(AppError::BadRequest("the reply is empty".into()));
    }
    if body.chars().count() > 20_000 {
        return Err(AppError::BadRequest("the reply is too long".into()));
    }
    let mut tx = state.db.begin().await?;
    let note = sqlx::query("INSERT INTO ticket_notes (ticket_id, author_id, body, is_public, email_status, email_error) VALUES (?, ?, ?, 1, 'skipped', 'written on the service portal')")
        .bind(tid)
        .bind(me.id)
        .bind(body)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    crate::attachments::claim(&mut tx, tid, note, me.id, &req.attachment_ids).await?;
    sqlx::query("UPDATE tickets SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?").bind(tid).execute(&mut *tx).await?;
    tx.commit().await?;
    crate::watchers::notify_note(&state, tid, &me, body, vec![]);
    state.live.tickets_changed();
    one(State(state), CurrentUser(me), Path(id)).await
}

#[derive(Deserialize)]
pub struct UploadQuery {
    pub name: String,
}

/// POST /api/portal/tickets/{id}/files?name=…, raw body: a file for the
/// reply about to be sent. Until the reply claims it, only staff see it.
async fn upload(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Query(q): Query<UploadQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<crate::attachments::FileRef>> {
    let tid = my_ticket_id(&state, &me, &id).await?;
    tickets::ensure_not_closed(&state.db, tid).await?;
    crate::attachments::check_size(&state.db, body.len()).await?;
    let ct = crate::attachments::clean_type(headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()));
    let aid = crate::attachments::store(&state.db, tid, None, &q.name, &ct, &body, me.id).await?;
    let a = crate::attachments::one(&state.db, aid).await?;
    Ok(Json(crate::attachments::FileRef { id: a.id, filename: a.filename, size: a.size }))
}

/// GET /api/portal/tickets/{id}/files/{file}: a file on one of the
/// ticket's public notes.
async fn download(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, file)): Path<(String, i64)>,
) -> AppResult<axum::response::Response> {
    let tid = my_ticket_id(&state, &me, &id).await?;
    crate::attachments::public_download(&state.db, tid, file).await
}

#[derive(Deserialize)]
pub struct Lookup {
    #[serde(default)]
    pub q: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

/// GET /api/portal/users?q=: people, for user variables (20 at most).
async fn users(State(state): State<AppState>, _u: CurrentUser, Query(q): Query<Lookup>) -> AppResult<Json<Vec<Choice>>> {
    let like = format!("%{}%", q.q.trim().replace(['%', '_'], ""));
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, COALESCE(NULLIF(display_name, ''), username) AS name FROM users
         WHERE is_active AND NOT is_system AND (display_name LIKE ?1 OR username LIKE ?1)
         ORDER BY name COLLATE NOCASE LIMIT 20",
    )
    .bind(like)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.into_iter().map(|(id, name)| Choice { id: id.to_string(), name }).collect()))
}

/// GET /api/portal/cis?q=: Configuration Items that aren't retired, for CI
/// variables (20 at most).
async fn find_cis(State(state): State<AppState>, _u: CurrentUser, Query(q): Query<Lookup>) -> AppResult<Json<Vec<Choice>>> {
    let like = format!("%{}%", q.q.trim().replace(['%', '_'], ""));
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, name FROM cis WHERE status != 'retired' AND name LIKE ? ORDER BY name COLLATE NOCASE LIMIT 20",
    )
    .bind(like)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.into_iter().map(|(id, name)| Choice { id: cis::format_id(id), name }).collect()))
}

/// Portal API: `/api/portal` on the portal's server.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/forms", get(forms))
        .route("/tickets", get(mine).post(raise))
        .route("/tickets/{id}", get(one))
        .route("/tickets/{id}/notes", post(reply))
        .route(
            "/tickets/{id}/files",
            post(upload).layer(DefaultBodyLimit::max((crate::attachments::HARD_MAX_MB * 1024 * 1024) as usize)),
        )
        .route("/tickets/{id}/files/{file}", get(download))
        .route("/users", get(users))
        .route("/cis", get(find_cis))
        // Published, public knowledge base articles (kb.rs).
        .nest("/kb", crate::kb::portal_router())
        // Contacts with an emailed link; no sign-in (contact_access.rs).
        .nest("/contact", crate::contact_access::portal_router())
        .nest("/survey", crate::satisfaction::portal_router())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(kind: &str, required: bool) -> Variable {
        Variable {
            key: "k".into(),
            label: "Thing".into(),
            kind: kind.into(),
            required,
            options: vec!["Laptop".into(), "Desktop".into()],
            help: String::new(),
        }
    }

    #[test]
    fn fills_templates() {
        let v = HashMap::from([("name".to_string(), "Sam".to_string()), ("requester".to_string(), "Blair".to_string())]);
        assert_eq!(fill("New starter: {{name}} (for {{ requester }})", &v), "New starter: Sam (for Blair)");
        assert_eq!(fill("{{unknown}} stays, {{name", &v), "{{unknown}} stays, {{name");
        assert_eq!(fill("no placeholders", &v), "no placeholders");
        assert_eq!(fill("{{name}}{{name}}", &v), "SamSam");
    }

    #[test]
    fn checks_values() {
        assert!(check_value(&var("text", true), Some("  ")).is_err());
        assert_eq!(check_value(&var("text", false), None).unwrap(), None);
        assert_eq!(check_value(&var("text", true), Some(" hi ")).unwrap().as_deref(), Some("hi"));
        assert!(check_value(&var("choice", true), Some("Tablet")).is_err());
        assert!(check_value(&var("choice", true), Some("Laptop")).is_ok());
        assert!(check_value(&var("date", true), Some("2026-13-01")).is_err());
        assert!(check_value(&var("date", true), Some("2026-12-24")).is_ok());
        assert!(check_value(&var("text", true), Some(&"x".repeat(501))).is_err());
        assert!(check_value(&var("textarea", true), Some(&"x".repeat(501))).is_ok());
    }

    #[test]
    fn checks_variables() {
        let mut v = var("text", false);
        assert!(check_variable(&v).is_ok());
        v.key = "bad key".into();
        assert!(check_variable(&v).is_err());
        v.key = "requester".into();
        assert!(check_variable(&v).is_err());
        let mut c = var("choice", false);
        c.options = vec![" ".into()];
        assert!(check_variable(&c).is_err());
        let mut k = var("colour", false);
        k.key = "ok".into();
        assert!(check_variable(&k).is_err());
    }

    #[tokio::test]
    async fn users_are_contacts() {
        let db = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&db).await.unwrap();
        // A caller who later gets an account keeps their contact.
        sqlx::query("INSERT INTO contacts (name, email) VALUES ('Sam caller', 'sam@example.com')").execute(&db).await.unwrap();
        let sam = sqlx::query("INSERT INTO users (username, display_name, email) VALUES ('sam', 'Sam Smith', 'SAM@example.com')")
            .execute(&db)
            .await
            .unwrap()
            .last_insert_rowid();
        let lee = sqlx::query("INSERT INTO users (username) VALUES ('lee')").execute(&db).await.unwrap().last_insert_rowid();
        let contact = |u: i64| {
            let db = db.clone();
            async move {
                sqlx::query_as::<_, (String, Option<String>)>("SELECT name, email FROM contacts WHERE user_id = ?")
                    .bind(u)
                    .fetch_one(&db)
                    .await
                    .unwrap()
            }
        };
        assert_eq!(contact(sam).await, ("Sam caller".into(), Some("sam@example.com".into())));
        assert_eq!(contact(lee).await, ("lee".into(), None));
        // It follows the user's name and email, unless another contact has it.
        sqlx::query("UPDATE users SET display_name = 'Sam S', email = 'sam2@example.com' WHERE id = ?").bind(sam).execute(&db).await.unwrap();
        assert_eq!(contact(sam).await, ("Sam S".into(), Some("sam2@example.com".into())));
        sqlx::query("INSERT INTO contacts (name, email) VALUES ('Other', 'taken@example.com')").execute(&db).await.unwrap();
        sqlx::query("UPDATE users SET email = 'taken@example.com' WHERE id = ?").bind(lee).execute(&db).await.unwrap();
        assert_eq!(contact(lee).await, ("lee".into(), None));
        // The system user has none.
        let system: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contacts c JOIN users u ON u.id = c.user_id WHERE u.is_system")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(system, 0);
    }
}
