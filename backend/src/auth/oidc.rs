//! OpenID Connect login (authorization code flow + PKCE), e.g. PocketID.
//!
//! Flow:
//! 1. `GET /api/auth/oidc/{slug}/login` reads the provider's discovery
//!    document, stores a one-time `state`, `nonce` and PKCE verifier, and
//!    redirects the browser to the provider.
//! 2. The provider redirects back to `/api/auth/oidc/{slug}/callback` with a
//!    `code`. We consume the `state`, swap the code for tokens at the token
//!    endpoint (server to server, with the client secret and PKCE verifier),
//!    and verify the ID token: signature against the provider's JWKS, issuer,
//!    audience, expiry and nonce.
//! 3. The verified claims are matched to a OneTicket user (see
//!    `resolve_user`), mapped groups are synced, and a normal session starts.

use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Redirect, Response},
    routing::get,
    Json, Router,
};
use axum_extra::extract::CookieJar;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use super::session::{self, random_token};
use super::CurrentUser;
use crate::{
    crypto::SecretBox,
    error::{AppError, AppResult},
    users::{self, ensure_admin_remains, require_admin, Profile},
    AppState,
};

// ---------------------------------------------------------------- providers

#[derive(Clone, sqlx::FromRow)]
pub struct Provider {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub scopes: String,
    pub groups_claim: String,
    pub allow_email_adoption: bool,
    pub auto_create_users: bool,
    pub enabled: bool,
    pub created_at: String,
}

/// What the admin API returns. The secret is never sent back.
#[derive(Serialize)]
pub struct ProviderView {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub issuer_url: String,
    pub client_id: String,
    pub has_client_secret: bool,
    pub scopes: String,
    pub groups_claim: String,
    pub allow_email_adoption: bool,
    pub auto_create_users: bool,
    pub enabled: bool,
    pub created_at: String,
    /// Register this exact URL as the redirect URI at the provider.
    pub callback_url: String,
}

impl Provider {
    fn view(self, base: &str) -> ProviderView {
        ProviderView {
            callback_url: callback_url(base, &self.slug),
            id: self.id,
            slug: self.slug,
            name: self.name,
            issuer_url: self.issuer_url,
            client_id: self.client_id,
            has_client_secret: self.client_secret.is_some(),
            scopes: self.scopes,
            groups_claim: self.groups_claim,
            allow_email_adoption: self.allow_email_adoption,
            auto_create_users: self.auto_create_users,
            enabled: self.enabled,
            created_at: self.created_at,
        }
    }
}

/// The settings stored sealed in `settings_enc` (migration 0034): all but
/// what the public sign-in page shows (slug, name) and `enabled`.
#[derive(Serialize, Deserialize)]
struct Sealed {
    issuer_url: String,
    client_id: String,
    client_secret: Option<String>,
    scopes: String,
    groups_claim: String,
    allow_email_adoption: bool,
    auto_create_users: bool,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    slug: String,
    name: String,
    enabled: bool,
    created_at: String,
    settings_enc: Option<String>,
}

const SELECT_ROW: &str = "SELECT id, slug, name, enabled, created_at, settings_enc FROM oidc_providers";

impl Row {
    fn open(self, secrets: &SecretBox) -> AppResult<Provider> {
        let sealed = self.settings_enc.ok_or_else(|| anyhow::anyhow!("OIDC provider {} is not sealed", self.id))?;
        let s: Sealed = serde_json::from_str(&secrets.decrypt(&sealed)?).map_err(anyhow::Error::from)?;
        Ok(Provider {
            id: self.id,
            slug: self.slug,
            name: self.name,
            issuer_url: s.issuer_url,
            client_id: s.client_id,
            client_secret: s.client_secret,
            scopes: s.scopes,
            groups_claim: s.groups_claim,
            allow_email_adoption: s.allow_email_adoption,
            auto_create_users: s.auto_create_users,
            enabled: self.enabled,
            created_at: self.created_at,
        })
    }
}

fn seal(p: &Provider, secrets: &SecretBox) -> anyhow::Result<String> {
    secrets.encrypt(&serde_json::to_string(&Sealed {
        issuer_url: p.issuer_url.clone(),
        client_id: p.client_id.clone(),
        client_secret: p.client_secret.clone(),
        scopes: p.scopes.clone(),
        groups_claim: p.groups_claim.clone(),
        allow_email_adoption: p.allow_email_adoption,
        auto_create_users: p.auto_create_users,
    })?)
}

/// Writes the sealed settings and blanks the old plain columns.
async fn store_sealed(db: &SqlitePool, id: i64, sealed: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE oidc_providers SET settings_enc = ?, issuer_url = '', client_id = '', client_secret = NULL,
                scopes = '', groups_claim = '', allow_email_adoption = 0, auto_create_users = 0
         WHERE id = ?",
    )
    .bind(sealed)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

/// On start: seals providers saved before migration 0034.
pub async fn seal_existing(db: &SqlitePool, secrets: &SecretBox) -> anyhow::Result<()> {
    let plain: Vec<Provider> = sqlx::query_as("SELECT * FROM oidc_providers WHERE settings_enc IS NULL").fetch_all(db).await?;
    for p in &plain {
        store_sealed(db, p.id, &seal(p, secrets)?).await?;
    }
    if !plain.is_empty() {
        tracing::info!("sealed the settings of {} OIDC provider(s) with SECRET_KEY", plain.len());
    }
    Ok(())
}

/// Key rotation (OLD_SECRET_KEY): re-seals provider settings under the new
/// key; ones the new key already opens are left alone.
pub async fn rekey(db: &SqlitePool, old: &SecretBox, new: &SecretBox) -> anyhow::Result<()> {
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, settings_enc FROM oidc_providers WHERE settings_enc IS NOT NULL").fetch_all(db).await?;
    for (id, sealed) in rows {
        if new.decrypt(&sealed).is_ok() {
            continue;
        }
        let plain = old
            .decrypt(&sealed)
            .map_err(|_| anyhow::anyhow!("OIDC provider {id} opens with neither SECRET_KEY nor OLD_SECRET_KEY"))?;
        sqlx::query("UPDATE oidc_providers SET settings_enc = ? WHERE id = ?").bind(new.encrypt(&plain)?).bind(id).execute(db).await?;
        tracing::info!("re-encrypted OIDC provider {id} with the new SECRET_KEY");
    }
    Ok(())
}

/// Opens every provider's sealed settings (`oneticket verify`); returns how
/// many there are.
pub async fn open_all(db: &SqlitePool, secrets: &SecretBox) -> anyhow::Result<usize> {
    let rows: Vec<Row> = sqlx::query_as(SELECT_ROW).fetch_all(db).await?;
    let n = rows.len();
    for r in rows {
        let (id, slug) = (r.id, r.slug.clone());
        r.open(secrets).map_err(|e| anyhow::anyhow!("provider {id} ({slug}) doesn't open: {e}"))?;
    }
    Ok(n)
}

/// What the sign-in page lists.
#[derive(sqlx::FromRow)]
pub struct PublicProvider {
    pub slug: String,
    pub name: String,
}

pub async fn enabled_providers(db: &SqlitePool) -> sqlx::Result<Vec<PublicProvider>> {
    sqlx::query_as("SELECT slug, name FROM oidc_providers WHERE enabled = 1 ORDER BY name").fetch_all(db).await
}

async fn provider_by_id(db: &SqlitePool, secrets: &SecretBox, id: i64) -> AppResult<Provider> {
    sqlx::query_as::<_, Row>(&format!("{SELECT_ROW} WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)?
        .open(secrets)
}

/// Public base URL, e.g. https://tickets.example.com. PUBLIC_URL wins;
/// otherwise it's worked out from the reverse proxy's forwarded headers.
pub fn base_url(state: &AppState, headers: &HeaderMap) -> String {
    let configured = if state.portal { &state.config.portal_public_url } else { &state.config.public_url };
    if let Some(u) = configured {
        return u.trim_end_matches('/').to_string();
    }
    let h = |k: &str| {
        headers.get(k).and_then(|v| v.to_str().ok()).map(|s| s.split(',').next().unwrap_or("").trim().to_string())
    };
    let proto = h("x-forwarded-proto").unwrap_or_else(|| "http".into());
    let host = h("x-forwarded-host").or_else(|| h("host")).unwrap_or_else(|| "localhost".into());
    format!("{proto}://{host}")
}

fn callback_url(base: &str, slug: &str) -> String {
    format!("{base}/api/auth/oidc/{slug}/callback")
}

#[derive(Deserialize)]
pub struct ProviderInput {
    pub slug: Option<String>,
    pub name: Option<String>,
    pub issuer_url: Option<String>,
    pub client_id: Option<String>,
    /// Empty or absent on update keeps the stored secret; `clear_client_secret`
    /// removes it (public client).
    pub client_secret: Option<String>,
    #[serde(default)]
    pub clear_client_secret: bool,
    pub scopes: Option<String>,
    pub groups_claim: Option<String>,
    pub allow_email_adoption: Option<bool>,
    pub auto_create_users: Option<bool>,
    pub enabled: Option<bool>,
}

fn valid_slug(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(40).collect()
}

fn validate(p: &Provider) -> AppResult<()> {
    if !valid_slug(&p.slug) {
        return Err(AppError::BadRequest("slug must be lowercase letters, digits and dashes".into()));
    }
    if p.name.trim().is_empty() || p.client_id.trim().is_empty() {
        return Err(AppError::BadRequest("name and client ID are required".into()));
    }
    let u = url::Url::parse(&p.issuer_url).map_err(|_| AppError::BadRequest("issuer URL is not a valid URL".into()))?;
    if u.scheme() != "https" && u.host_str() != Some("localhost") && !u.host_str().unwrap_or("").ends_with(".local") {
        // Plain http is only tolerated for local testing.
        tracing::warn!("OIDC issuer {} is not https", p.issuer_url);
    }
    if !p.scopes.split_whitespace().any(|s| s == "openid") {
        return Err(AppError::BadRequest("scopes must include openid".into()));
    }
    Ok(())
}

fn apply(mut p: Provider, req: ProviderInput) -> Provider {
    let t = |s: String| s.trim().to_string();
    if let Some(v) = req.slug {
        p.slug = t(v).to_lowercase();
    }
    if let Some(v) = req.name {
        p.name = t(v);
    }
    if let Some(v) = req.issuer_url {
        p.issuer_url = t(v).trim_end_matches('/').to_string();
    }
    if let Some(v) = req.client_id {
        p.client_id = t(v);
    }
    if let Some(v) = req.client_secret.map(t).filter(|s| !s.is_empty()) {
        p.client_secret = Some(v);
    }
    if req.clear_client_secret {
        p.client_secret = None;
    }
    if let Some(v) = req.scopes {
        p.scopes = v.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    if let Some(v) = req.groups_claim {
        p.groups_claim = t(v);
    }
    if let Some(v) = req.allow_email_adoption {
        p.allow_email_adoption = v;
    }
    if let Some(v) = req.auto_create_users {
        p.auto_create_users = v;
    }
    if let Some(v) = req.enabled {
        p.enabled = v;
    }
    p
}

fn conflict(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => AppError::Conflict("that slug is already used".into()),
        e => e.into(),
    }
}

async fn save(db: &SqlitePool, secrets: &SecretBox, p: &Provider) -> AppResult<i64> {
    validate(p)?;
    let id = if p.id == 0 {
        sqlx::query("INSERT INTO oidc_providers (slug, name, issuer_url, client_id, enabled) VALUES (?, ?, '', '', ?)")
            .bind(&p.slug)
            .bind(&p.name)
            .bind(p.enabled)
            .execute(db)
            .await
            .map_err(conflict)?
            .last_insert_rowid()
    } else {
        sqlx::query("UPDATE oidc_providers SET slug = ?, name = ?, enabled = ? WHERE id = ?")
            .bind(&p.slug)
            .bind(&p.name)
            .bind(p.enabled)
            .bind(p.id)
            .execute(db)
            .await
            .map_err(conflict)?;
        p.id
    };
    store_sealed(db, id, &seal(p, secrets)?).await?;
    Ok(id)
}

async fn admin_list(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    headers: HeaderMap,
) -> AppResult<Json<Vec<ProviderView>>> {
    require_admin(&me)?;
    let base = base_url(&state, &headers);
    let rows: Vec<Row> = sqlx::query_as(&format!("{SELECT_ROW} ORDER BY name")).fetch_all(&state.db).await?;
    let all = rows.into_iter().map(|r| r.open(&state.secrets)).collect::<AppResult<Vec<_>>>()?;
    Ok(Json(all.into_iter().map(|p| p.view(&base)).collect()))
}

async fn admin_get(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Json<ProviderView>> {
    require_admin(&me)?;
    Ok(Json(provider_by_id(&state.db, &state.secrets, id).await?.view(&base_url(&state, &headers))))
}

async fn admin_create(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    headers: HeaderMap,
    Json(req): Json<ProviderInput>,
) -> AppResult<Json<ProviderView>> {
    require_admin(&me)?;
    let blank = Provider {
        id: 0,
        slug: String::new(),
        name: String::new(),
        issuer_url: String::new(),
        client_id: String::new(),
        client_secret: None,
        scopes: "openid email profile groups".into(),
        groups_claim: "groups".into(),
        allow_email_adoption: true,
        auto_create_users: true,
        enabled: true,
        created_at: String::new(),
    };
    let mut p = apply(blank, req);
    if p.slug.is_empty() {
        p.slug = slugify(&p.name);
    }
    let id = save(&state.db, &state.secrets, &p).await?;
    Ok(Json(provider_by_id(&state.db, &state.secrets, id).await?.view(&base_url(&state, &headers))))
}

async fn admin_update(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<ProviderInput>,
) -> AppResult<Json<ProviderView>> {
    require_admin(&me)?;
    let p = apply(provider_by_id(&state.db, &state.secrets, id).await?, req);
    save(&state.db, &state.secrets, &p).await?;
    Ok(Json(provider_by_id(&state.db, &state.secrets, id).await?.view(&base_url(&state, &headers))))
}

/// Deleting a provider also removes its linked identities and group mappings.
/// Users themselves stay (they can still use a password if they have one).
async fn admin_delete(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    require_admin(&me)?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM group_members WHERE source = ?").bind(format!("oidc:{id}")).execute(&mut *tx).await?;
    let r = sqlx::query("DELETE FROM oidc_providers WHERE id = ?").bind(id).execute(&mut *tx).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    ensure_admin_remains(&mut tx).await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct TestResult {
    ok: bool,
    message: String,
    authorization_endpoint: Option<String>,
    token_endpoint: Option<String>,
    scopes_supported: Vec<String>,
    claims_supported: Vec<String>,
}

/// Fetch the discovery document so admins can check the issuer URL.
async fn admin_test(
    State(state): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<i64>,
) -> AppResult<Json<TestResult>> {
    require_admin(&me)?;
    let p = provider_by_id(&state.db, &state.secrets, id).await?;
    Ok(Json(match discover(&state.http, &p.issuer_url).await {
        Ok(d) => {
            let missing: Vec<_> = p
                .scopes
                .split_whitespace()
                .filter(|s| !d.scopes_supported.is_empty() && !d.scopes_supported.iter().any(|x| x == s))
                .collect();
            TestResult {
                ok: true,
                message: if missing.is_empty() {
                    "Discovery document found.".into()
                } else {
                    format!(
                        "Discovery document found, but the provider doesn't list these scopes: {}",
                        missing.join(", ")
                    )
                },
                authorization_endpoint: Some(d.authorization_endpoint),
                token_endpoint: Some(d.token_endpoint),
                scopes_supported: d.scopes_supported,
                claims_supported: d.claims_supported,
            }
        }
        Err(e) => TestResult {
            ok: false,
            message: format!("{e:#}"),
            authorization_endpoint: None,
            token_endpoint: None,
            scopes_supported: vec![],
            claims_supported: vec![],
        },
    }))
}

pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/", get(admin_list).post(admin_create))
        .route("/{id}", get(admin_get).patch(admin_update).delete(admin_delete))
        .route("/{id}/test", axum::routing::post(admin_test))
}

// ---------------------------------------------------------------- protocol

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    userinfo_endpoint: Option<String>,
    #[serde(default)]
    token_endpoint_auth_methods_supported: Vec<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
    #[serde(default)]
    claims_supported: Vec<String>,
}

async fn discover(http: &reqwest::Client, issuer: &str) -> anyhow::Result<Discovery> {
    let issuer = issuer.trim_end_matches('/');
    let url = format!("{issuer}/.well-known/openid-configuration");
    let d: Discovery = http
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
        .map_err(|e| anyhow::anyhow!("{url} is not a valid discovery document: {e}"))?;
    if d.issuer.trim_end_matches('/') != issuer {
        anyhow::bail!("discovery document says issuer is {}, expected {issuer}", d.issuer);
    }
    Ok(d)
}

fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

#[derive(Deserialize)]
pub struct LoginQuery {
    next: Option<String>,
}

/// Only allow redirects back into this app.
fn safe_next(next: Option<&str>) -> String {
    match next {
        Some(n) if n.starts_with('/') && !n.starts_with("//") && !n.contains('\\') => n.to_string(),
        _ => "/".into(),
    }
}

fn error_redirect(msg: &str) -> Response {
    let enc: String = url::form_urlencoded::byte_serialize(msg.as_bytes()).collect();
    Redirect::to(&format!("/login?error={enc}")).into_response()
}

async fn load_enabled(db: &SqlitePool, secrets: &SecretBox, slug: &str) -> AppResult<Provider> {
    sqlx::query_as::<_, Row>(&format!("{SELECT_ROW} WHERE slug = ? AND enabled = 1"))
        .bind(slug)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound)?
        .open(secrets)
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(q): Query<LoginQuery>,
) -> Response {
    match login_inner(&state, &headers, &slug, q).await {
        Ok(url) => Redirect::to(&url).into_response(),
        Err(e) => {
            tracing::warn!("OIDC login start failed for {slug}: {e:#}");
            error_redirect("Couldn't reach the sign-in provider. Please try again or ask an administrator.")
        }
    }
}

async fn login_inner(state: &AppState, headers: &HeaderMap, slug: &str, q: LoginQuery) -> anyhow::Result<String> {
    let p = load_enabled(&state.db, &state.secrets, slug).await.map_err(|_| anyhow::anyhow!("unknown provider"))?;
    let d = discover(&state.http, &p.issuer_url).await?;
    let (st, nonce, verifier) = (random_token(24), random_token(24), random_token(32));

    sqlx::query("DELETE FROM oidc_logins WHERE created_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-10 minutes')")
        .execute(&state.db)
        .await?;
    sqlx::query("INSERT INTO oidc_logins (state, provider_id, nonce, pkce_verifier, next_path) VALUES (?, ?, ?, ?, ?)")
        .bind(&st)
        .bind(p.id)
        .bind(&nonce)
        .bind(&verifier)
        .bind(safe_next(q.next.as_deref()))
        .execute(&state.db)
        .await?;

    let mut url = url::Url::parse(&d.authorization_endpoint)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &p.client_id)
        .append_pair("redirect_uri", &callback_url(&base_url(state, headers), &p.slug))
        .append_pair("scope", &p.scopes)
        .append_pair("state", &st)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &pkce_challenge(&verifier))
        .append_pair("code_challenge_method", "S256");
    Ok(url.into())
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Errors shown to the user on the login page. Anything else is logged and
/// shown as a generic message.
#[derive(Debug, thiserror::Error)]
enum LoginError {
    #[error("{0}")]
    User(String),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl From<sqlx::Error> for LoginError {
    fn from(e: sqlx::Error) -> Self {
        LoginError::Other(e.into())
    }
}

fn user_err(s: impl Into<String>) -> LoginError {
    LoginError::User(s.into())
}

async fn callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Path(slug): Path<String>,
    Query(q): Query<CallbackQuery>,
) -> Response {
    match callback_inner(&state, &headers, jar, &slug, q).await {
        Ok((jar, next)) => (jar, Redirect::to(&next)).into_response(),
        Err(LoginError::User(msg)) => {
            tracing::info!("OIDC login via {slug} refused: {msg}");
            error_redirect(&msg)
        }
        Err(LoginError::Other(e)) => {
            tracing::warn!("OIDC callback failed for {slug}: {e:#}");
            error_redirect("Sign-in failed. Please try again or ask an administrator to check the logs.")
        }
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: Option<String>,
    access_token: Option<String>,
}

async fn callback_inner(
    state: &AppState,
    headers: &HeaderMap,
    jar: CookieJar,
    slug: &str,
    q: CallbackQuery,
) -> Result<(CookieJar, String), LoginError> {
    if let Some(e) = q.error {
        return Err(user_err(format!("The provider said: {}", q.error_description.unwrap_or(e))));
    }
    let (code, st) = match (q.code, q.state) {
        (Some(c), Some(s)) => (c, s),
        _ => return Err(user_err("The sign-in response was incomplete.")),
    };
    let p = load_enabled(&state.db, &state.secrets, slug).await.map_err(|_| user_err("That sign-in method is not available."))?;

    // The state is single-use and must belong to this provider.
    let pending: Option<(i64, String, String, String)> = sqlx::query_as(
        "DELETE FROM oidc_logins WHERE state = ?
           AND created_at >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-10 minutes')
         RETURNING provider_id, nonce, pkce_verifier, next_path",
    )
    .bind(&st)
    .fetch_optional(&state.db)
    .await?;
    let (provider_id, nonce, verifier, next) = match pending {
        Some(v) if v.0 == p.id => v,
        _ => return Err(user_err("That sign-in link expired. Please try again.")),
    };

    let d = discover(&state.http, &p.issuer_url).await?;

    // Exchange the code.
    let redirect_uri = callback_url(&base_url(state, headers), &p.slug);
    let mut form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("code_verifier", verifier),
    ];
    let mut req = state.http.post(&d.token_endpoint);
    match &p.client_secret {
        Some(secret) => {
            let methods = &d.token_endpoint_auth_methods_supported;
            let basic_ok = methods.is_empty() || methods.iter().any(|m| m == "client_secret_basic");
            if basic_ok {
                let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
                req = req.basic_auth(enc(&p.client_id), Some(enc(secret)));
            } else {
                form.push(("client_id", p.client_id.clone()));
                form.push(("client_secret", secret.clone()));
            }
        }
        None => form.push(("client_id", p.client_id.clone())),
    }
    let resp = req.form(&form).send().await.map_err(anyhow::Error::from)?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!("token endpoint returned {status}: {body}").into());
    }
    let tokens: TokenResponse = resp.json().await.map_err(anyhow::Error::from)?;
    let id_token = tokens.id_token.ok_or_else(|| anyhow::anyhow!("no id_token in token response"))?;

    let mut claims = verify_id_token(&state.http, &d, &p.client_id, &id_token, &nonce).await?;

    // Fill in anything the ID token left out (often groups) from userinfo.
    if let (Some(at), Some(ui)) = (&tokens.access_token, &d.userinfo_endpoint) {
        match state.http.get(ui).bearer_auth(at).send().await.and_then(|r| r.error_for_status()) {
            Ok(r) => {
                if let Ok(info) = r.json::<Map<String, Value>>().await {
                    if info.get("sub") == claims.get("sub") {
                        for (k, v) in info {
                            claims.entry(k).or_insert(v);
                        }
                    }
                }
            }
            Err(e) => tracing::debug!("userinfo request failed: {e}"),
        }
    }

    let info = ClaimInfo::from_claims(&claims, &p.groups_claim)?;
    let user_id = resolve_user(&state.db, &p, &info).await?;
    sync_profile(&state.db, p.id, user_id, &info).await?;
    sync_groups(&state.db, provider_id, user_id, &info.groups).await?;
    sqlx::query("UPDATE user_identities SET last_login = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE provider_id = ? AND subject = ?")
        .bind(p.id)
        .bind(&info.sub)
        .execute(&state.db)
        .await?;

    let jar = session::start(state, jar, user_id).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok((jar, next))
}

const ALLOWED_ALGS: &[Algorithm] = &[
    Algorithm::RS256,
    Algorithm::RS384,
    Algorithm::RS512,
    Algorithm::PS256,
    Algorithm::PS384,
    Algorithm::PS512,
    Algorithm::ES256,
    Algorithm::ES384,
    Algorithm::EdDSA,
];

async fn verify_id_token(
    http: &reqwest::Client,
    d: &Discovery,
    client_id: &str,
    token: &str,
    nonce: &str,
) -> anyhow::Result<Map<String, Value>> {
    let header = jsonwebtoken::decode_header(token)?;
    if !ALLOWED_ALGS.contains(&header.alg) {
        anyhow::bail!("ID token uses unsupported algorithm {:?}", header.alg);
    }

    // Parse keys one by one so an unusual key in the set doesn't break login.
    #[derive(Deserialize)]
    struct RawSet {
        keys: Vec<Value>,
    }
    let set: RawSet = http.get(&d.jwks_uri).send().await?.error_for_status()?.json().await?;
    let keys: Vec<jsonwebtoken::jwk::Jwk> =
        set.keys.into_iter().filter_map(|k| serde_json::from_value(k).ok()).collect();
    let jwk = match &header.kid {
        Some(kid) => keys.iter().find(|k| k.common.key_id.as_deref() == Some(kid)),
        None if keys.len() == 1 => keys.first(),
        None => None,
    }
    .ok_or_else(|| anyhow::anyhow!("no matching signing key in JWKS"))?;
    let key = DecodingKey::from_jwk(jwk)?;

    let mut v = Validation::new(header.alg);
    v.set_issuer(&[&d.issuer]);
    v.set_audience(&[client_id]);
    v.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    let data = jsonwebtoken::decode::<Map<String, Value>>(token, &key, &v)?;
    let claims = data.claims;

    if claims.get("nonce").and_then(Value::as_str) != Some(nonce) {
        anyhow::bail!("ID token nonce mismatch");
    }
    if let Some(azp) = claims.get("azp").and_then(Value::as_str) {
        if azp != client_id {
            anyhow::bail!("ID token azp {azp} is not this client");
        }
    }
    Ok(claims)
}

struct ClaimInfo {
    sub: String,
    email: Option<String>,
    email_verified: bool,
    username: Option<String>,
    name: Option<String>,
    groups: Vec<String>,
}

/// Look up a dot-separated path such as `realm_access.roles`.
fn claim_path<'a>(claims: &'a Map<String, Value>, path: &str) -> Option<&'a Value> {
    let mut parts = path.split('.');
    let mut cur = claims.get(parts.next()?)?;
    for part in parts {
        cur = cur.get(part)?;
    }
    Some(cur)
}

impl ClaimInfo {
    fn from_claims(c: &Map<String, Value>, groups_claim: &str) -> anyhow::Result<Self> {
        let s = |k: &str| c.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(String::from);
        let groups = match claim_path(c, groups_claim) {
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            Some(Value::String(g)) => g.split_whitespace().map(String::from).collect(),
            _ => vec![],
        };
        let email_verified = match c.get("email_verified") {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(v)) => v == "true",
            _ => false,
        };
        Ok(ClaimInfo {
            sub: s("sub").ok_or_else(|| anyhow::anyhow!("ID token has no sub"))?,
            email: s("email"),
            email_verified,
            username: s("preferred_username"),
            name: s("name"),
            groups,
        })
    }
}

/// Decide which OneTicket user this login belongs to:
/// 1. An identity already linked to (provider, sub) wins.
/// 2. Otherwise, if adoption is on and the provider says the email is
///    verified, link to the one existing user with that email. Only emails
///    set by an admin or a provider count: a user who set their own email
///    (`email_self_set`) is never adopted, or anyone could claim another
///    person's first SSO sign-in (and their groups) by copying their email.
///    A user already linked to this provider under another subject is not
///    adopted either.
/// 3. Otherwise, if auto-create is on, create a new SSO-only user.
async fn resolve_user(db: &SqlitePool, p: &Provider, info: &ClaimInfo) -> Result<i64, LoginError> {
    let linked: Option<(i64, bool)> = sqlx::query_as(
        "SELECT u.id, u.is_active FROM user_identities i JOIN users u ON u.id = i.user_id
         WHERE i.provider_id = ? AND i.subject = ?",
    )
    .bind(p.id)
    .bind(&info.sub)
    .fetch_optional(db)
    .await?;
    if let Some((id, active)) = linked {
        if !active {
            return Err(user_err("Your OneTicket account is disabled."));
        }
        return Ok(id);
    }

    if p.allow_email_adoption {
        if let (Some(email), true) = (&info.email, info.email_verified) {
            let matches: Vec<(i64, bool, bool, bool)> = sqlx::query_as(
                "SELECT id, is_active, email_self_set,
                        EXISTS (SELECT 1 FROM user_identities i WHERE i.user_id = users.id AND i.provider_id = ?)
                 FROM users WHERE email = ? COLLATE NOCASE AND NOT is_service",
            )
            .bind(p.id)
            .bind(email)
            .fetch_all(db)
            .await?;
            match matches.as_slice() {
                [(_, _, true, _)] | [(_, _, _, true)] => {
                    tracing::warn!(
                        "not linking {} identity {} by email: the matching user set their own email or is already linked to this provider",
                        p.slug,
                        info.sub
                    );
                    return Err(user_err(
                        "A OneTicket account with your email exists, but it can't be linked automatically. Ask an administrator to confirm the email on your account.",
                    ));
                }
                [(id, true, false, false)] => {
                    link(db, *id, p.id, &info.sub).await?;
                    tracing::info!("linked {} identity {} to existing user {id} by verified email", p.slug, info.sub);
                    return Ok(*id);
                }
                [(_, false, _, _)] => return Err(user_err("Your OneTicket account is disabled.")),
                [] => {}
                _ => {
                    return Err(user_err(
                        "More than one OneTicket account uses your email. Ask an administrator to link your account.",
                    ))
                }
            }
        }
    }

    if !p.auto_create_users {
        return Err(user_err("You don't have a OneTicket account yet. Ask an administrator to create one."));
    }
    if let Some(email) = &info.email {
        // Never create a second account with an email that's already in use.
        let taken: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE email = ? COLLATE NOCASE")
            .bind(email)
            .fetch_one(db)
            .await?;
        if taken > 0 {
            return Err(user_err(if p.allow_email_adoption {
                "An account with your email exists, but your provider hasn't verified your email, so it can't be linked automatically. Ask an administrator."
            } else {
                "An account with your email already exists. Ask an administrator to link it."
            }));
        }
    }
    let base = info
        .username
        .clone()
        .or_else(|| info.email.as_deref().and_then(|e| e.split('@').next()).map(String::from))
        .unwrap_or_else(|| format!("{}-user", p.slug));
    let base: String = base.chars().filter(|c| !c.is_whitespace()).collect();
    // Only keep an email the provider verified; sync_profile fills in the rest.
    let email = info.email.clone().filter(|_| info.email_verified);
    let profile = || Profile { display_name: info.name.clone(), email: email.clone(), ..Default::default() };
    let origin = format!("oidc:{}", p.slug);
    let mut id = None;
    for n in 0..50 {
        let candidate = if n == 0 { base.clone() } else { format!("{base}{}", n + 1) };
        match users::insert_user(db, &candidate, None, profile(), &origin).await {
            Ok(i) => {
                id = Some(i);
                break;
            }
            Err(AppError::Conflict(_)) => continue,
            Err(e) => return Err(anyhow::anyhow!("{e}").into()),
        }
    }
    let id = id.ok_or_else(|| anyhow::anyhow!("couldn't find a free username for {base}"))?;
    link(db, id, p.id, &info.sub).await?;
    tracing::info!("created user {id} from {} identity {}", p.slug, info.sub);
    Ok(id)
}

async fn link(db: &SqlitePool, user_id: i64, provider_id: i64, sub: &str) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO user_identities (user_id, provider_id, subject) VALUES (?, ?, ?)")
        .bind(user_id)
        .bind(provider_id)
        .bind(sub)
        .execute(db)
        .await
        .map(|_| ())
}

/// Make this provider manage the user's profile and copy its fields over,
/// on every sign-in. The name is managed when the provider sends one; the
/// email when it sends a verified one that no other user has. Managed fields
/// can't be edited in OneTicket (see `users::update`).
async fn sync_profile(db: &SqlitePool, provider_id: i64, user_id: i64, info: &ClaimInfo) -> Result<(), LoginError> {
    let name = users::clean(info.name.clone());
    let mut email = users::clean(info.email.clone()).filter(|_| info.email_verified);
    if let Some(e) = &email {
        if users::ensure_email_free(db, Some(e), Some(user_id)).await.is_err() {
            tracing::warn!("not syncing email for user {user_id}: another user already has {e}");
            email = None;
        }
    }
    sqlx::query(
        "UPDATE users SET managed_by = ?,
                managed_name = ?, display_name = COALESCE(?, display_name),
                managed_email = ?, email = COALESCE(?, email),
                email_self_set = CASE WHEN ? IS NOT NULL THEN 0 ELSE email_self_set END
         WHERE id = ?",
    )
    .bind(provider_id)
    .bind(name.is_some())
    .bind(&name)
    .bind(email.is_some())
    .bind(&email)
    .bind(&email)
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(())
}

/// Make the user's membership of mapped groups match the provider's groups.
/// Only memberships this provider created are removed; manual ones are kept.
/// If removing admin rights would leave no active admin, that removal is
/// skipped.
async fn sync_groups(db: &SqlitePool, provider_id: i64, user_id: i64, groups: &[String]) -> Result<(), LoginError> {
    let source = format!("oidc:{provider_id}");
    let mappings: Vec<(i64, String)> =
        sqlx::query_as("SELECT group_id, oidc_group FROM group_oidc_mappings WHERE provider_id = ?")
            .bind(provider_id)
            .fetch_all(db)
            .await?;
    let mut wanted: Vec<i64> = mappings.iter().filter(|(_, g)| groups.contains(g)).map(|(id, _)| *id).collect();
    wanted.sort();
    wanted.dedup();

    for gid in &wanted {
        sqlx::query("INSERT OR IGNORE INTO group_members (group_id, user_id, source) VALUES (?, ?, ?)")
            .bind(gid)
            .bind(user_id)
            .bind(&source)
            .execute(db)
            .await?;
    }

    let current: Vec<i64> = sqlx::query_scalar("SELECT group_id FROM group_members WHERE user_id = ? AND source = ?")
        .bind(user_id)
        .bind(&source)
        .fetch_all(db)
        .await?;
    for gid in current.into_iter().filter(|g| !wanted.contains(g)) {
        let mut tx = db.begin().await?;
        sqlx::query("DELETE FROM group_members WHERE group_id = ? AND user_id = ?")
            .bind(gid)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        if ensure_admin_remains(&mut tx).await.is_err() {
            tracing::warn!("not removing user {user_id} from group {gid}: they are the last administrator");
            continue; // tx dropped -> rolled back
        }
        tx.commit().await?;
    }
    Ok(())
}

pub fn router() -> Router<AppState> {
    Router::new().route("/{slug}/login", get(login)).route("/{slug}/callback", get(callback))
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::SqlitePoolOptions;

    use super::*;

    async fn db() -> SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    async fn provider(db: &SqlitePool) -> Provider {
        sqlx::query(
            "INSERT INTO oidc_providers (slug, name, issuer_url, client_id) VALUES ('pid', 'PocketID', 'https://id.test', 'c')",
        )
        .execute(db)
        .await
        .unwrap();
        // Saved the old way (before 0034), then sealed as on start.
        seal_existing(db, &test_secrets()).await.unwrap();
        let id: i64 = sqlx::query_scalar("SELECT id FROM oidc_providers WHERE slug = 'pid'").fetch_one(db).await.unwrap();
        provider_by_id(db, &test_secrets(), id).await.unwrap()
    }

    fn test_secrets() -> SecretBox {
        SecretBox::from_key(&[7; 32]).unwrap()
    }

    #[tokio::test]
    async fn provider_settings_are_sealed_and_rotate() {
        let db = db().await;
        let mut p = provider(&db).await;
        assert_eq!((p.issuer_url.as_str(), p.client_id.as_str()), ("https://id.test", "c"));
        p.client_secret = Some("s3cret-value".into());
        save(&db, &test_secrets(), &p).await.unwrap();
        let row: (String, String, Option<String>, String) =
            sqlx::query_as("SELECT issuer_url, client_id, client_secret, settings_enc FROM oidc_providers WHERE id = ?")
                .bind(p.id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!((row.0.as_str(), row.1.as_str(), row.2.as_deref()), ("", "", None));
        assert!(!row.3.contains("s3cret") && !row.3.contains("id.test"));
        // Rotation: re-sealed under the new key, a no-op the second time.
        let new = SecretBox::from_key(&[8; 32]).unwrap();
        rekey(&db, &test_secrets(), &new).await.unwrap();
        rekey(&db, &test_secrets(), &new).await.unwrap();
        assert!(provider_by_id(&db, &test_secrets(), p.id).await.is_err());
        let back = provider_by_id(&db, &new, p.id).await.unwrap();
        assert_eq!(back.client_secret.as_deref(), Some("s3cret-value"));
        assert_eq!(enabled_providers(&db).await.unwrap()[0].name, "PocketID");
    }

    fn claims(sub: &str, email: &str, verified: bool) -> ClaimInfo {
        ClaimInfo {
            sub: sub.into(),
            email: Some(email.into()),
            email_verified: verified,
            username: None,
            name: Some("From IdP".into()),
            groups: vec![],
        }
    }

    async fn local_user(db: &SqlitePool, username: &str, email: &str, self_set: bool) -> i64 {
        let profile = Profile { email: Some(email.into()), ..Default::default() };
        let id = users::insert_user(db, username, Some("password123"), profile, "local").await.unwrap();
        sqlx::query("UPDATE users SET email_self_set = ? WHERE id = ?")
            .bind(self_set)
            .bind(id)
            .execute(db)
            .await
            .unwrap();
        id
    }

    #[tokio::test]
    async fn adopts_user_whose_email_an_admin_set() {
        let db = db().await;
        let p = provider(&db).await;
        let id = local_user(&db, "alice", "Alice@corp.test", false).await;
        let got = resolve_user(&db, &p, &claims("s1", "alice@corp.test", true)).await.unwrap();
        assert_eq!(got, id);
    }

    #[tokio::test]
    async fn never_adopts_user_who_set_their_own_email() {
        let db = db().await;
        let p = provider(&db).await;
        local_user(&db, "mallory", "boss@corp.test", true).await;
        let err = resolve_user(&db, &p, &claims("s1", "boss@corp.test", true)).await.unwrap_err();
        assert!(matches!(err, LoginError::User(_)));
        let linked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_identities").fetch_one(&db).await.unwrap();
        assert_eq!(linked, 0);
    }

    #[tokio::test]
    async fn never_adopts_user_already_linked_to_the_provider() {
        let db = db().await;
        let p = provider(&db).await;
        let id = local_user(&db, "alice", "alice@corp.test", false).await;
        link(&db, id, p.id, "s1").await.unwrap();
        let err = resolve_user(&db, &p, &claims("s2", "alice@corp.test", true)).await.unwrap_err();
        assert!(matches!(err, LoginError::User(_)));
    }

    #[tokio::test]
    async fn never_adopts_on_unverified_email() {
        let db = db().await;
        let p = provider(&db).await;
        local_user(&db, "alice", "alice@corp.test", false).await;
        // Falls through to auto-create, which refuses because the email is taken.
        assert!(resolve_user(&db, &p, &claims("s1", "alice@corp.test", false)).await.is_err());
    }

    #[tokio::test]
    async fn auto_created_user_keeps_only_a_verified_email() {
        let db = db().await;
        let p = provider(&db).await;
        let id = resolve_user(&db, &p, &claims("s1", "new@corp.test", false)).await.unwrap();
        let email: Option<String> =
            sqlx::query_scalar("SELECT email FROM users WHERE id = ?").bind(id).fetch_one(&db).await.unwrap();
        assert_eq!(email, None);
    }

    #[tokio::test]
    async fn sync_profile_takes_over_name_and_email() {
        let db = db().await;
        let p = provider(&db).await;
        let id = local_user(&db, "alice", "old@corp.test", true).await;
        sync_profile(&db, p.id, id, &claims("s1", "alice@corp.test", true)).await.unwrap();
        let u = users::User::by_id(&db, id).await.unwrap().unwrap();
        assert_eq!(u.display_name.as_deref(), Some("From IdP"));
        assert_eq!(u.email.as_deref(), Some("alice@corp.test"));
        assert_eq!(u.managed_by.as_deref(), Some("PocketID"));
        assert!(u.managed_name && u.managed_email);
        let self_set: bool =
            sqlx::query_scalar("SELECT email_self_set FROM users WHERE id = ?").bind(id).fetch_one(&db).await.unwrap();
        assert!(!self_set);
    }

    #[tokio::test]
    async fn sync_profile_skips_unverified_or_taken_email() {
        let db = db().await;
        let p = provider(&db).await;
        let id = local_user(&db, "alice", "alice@corp.test", false).await;
        local_user(&db, "bob", "bob@corp.test", false).await;
        sync_profile(&db, p.id, id, &claims("s1", "bob@corp.test", true)).await.unwrap();
        let u = users::User::by_id(&db, id).await.unwrap().unwrap();
        assert_eq!(u.email.as_deref(), Some("alice@corp.test"));
        assert!(!u.managed_email);
        sync_profile(&db, p.id, id, &claims("s1", "x@corp.test", false)).await.unwrap();
        let u = users::User::by_id(&db, id).await.unwrap().unwrap();
        assert_eq!(u.email.as_deref(), Some("alice@corp.test"));
        assert!(!u.managed_email);
    }

    #[tokio::test]
    async fn emails_are_unique_case_insensitively() {
        let db = db().await;
        local_user(&db, "alice", "alice@corp.test", false).await;
        let profile = Profile { email: Some("ALICE@corp.test".into()), ..Default::default() };
        assert!(users::insert_user(&db, "alice2", None, profile, "local").await.is_err());
        let dup = sqlx::query("INSERT INTO users (username, email) VALUES ('x', 'Alice@Corp.test')").execute(&db).await;
        assert!(dup.is_err());
    }
}
