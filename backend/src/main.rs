mod auth;
mod audit;
mod attachments;
mod autoclose;
mod canned;
mod priority;
mod security;
mod portal;
mod reports;
mod sla;
mod tokens;
mod watchers;
mod branding;
mod cis;
mod config;
mod contact_access;
mod contacts;
mod crypto;
mod db;
mod encryption;
mod error;
mod groups;
mod images;
mod live;
mod monitors;
mod notes;
mod notifications;
mod notify;
mod preferences;
mod presence;
mod queues;
mod recurring;
mod search;
mod smtp;
mod mail_in;
mod hooks_out;
mod kb;
mod tickets;
mod satisfaction;
mod users;
mod verify;
mod webhooks;

use std::sync::Arc;

use axum::{routing::get, Router};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use tracing_subscriber::EnvFilter;

use crate::config::Config;

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::SqlitePool,
    pub config: Arc<Config>,
    /// Outbound HTTP (OIDC discovery, token and JWKS requests).
    pub http: reqwest::Client,
    pub secrets: crypto::SecretBox,
    /// Health checks (runs the URL monitors).
    pub monitors: monitors::Checker,
    /// Live updates to open browsers (`/api/events`).
    pub live: live::Live,
    /// Who is viewing or writing on which ticket (`/api/presence`).
    pub presence: presence::Presence,
    /// Whether the database is encrypted (db.rs).
    pub encrypted: bool,
    /// Failed password sign-ins, to rate-limit them.
    pub login_limiter: auth::ratelimit::LoginLimiter,
    /// This copy of the state serves the service portal (portal.rs): its
    /// own session cookie and public address.
    pub portal: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,tower_http=info")))
        .init();

    let config = Config::from_env()?;
    // The key comes first: with ENCRYPT_DATA the database needs it to open.
    let key_path = std::path::Path::new(&config.db_path).with_file_name("secret.key");
    let secrets = crypto::SecretBox::load(config.secret_key.as_deref(), &key_path)?;
    let old_secrets = config.old_secret_key.as_deref().map(crypto::SecretBox::from_base64).transpose()?;
    if std::env::args().nth(1).as_deref() == Some("verify") {
        return verify::run(&config, &secrets, old_secrets.as_ref()).await;
    }
    let (db, encrypted) = db::connect(&config).await?;
    if let Some(old) = &old_secrets {
        smtp::rekey(&db, old, &secrets).await?;
        mail_in::rekey(&db, old, &secrets).await?;
        hooks_out::rekey(&db, old, &secrets).await?;
        auth::oidc::rekey(&db, old, &secrets).await?;
    }
    auth::oidc::seal_existing(&db, &secrets).await?;
    users::bootstrap_admin(&db, &config).await?;
    notes::fail_interrupted_sends(&db).await?;

    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent(concat!("OneTicket/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let state = AppState {
        db,
        config: Arc::new(config),
        http,
        secrets,
        monitors: monitors::Checker::new()?,
        live: live::Live::new(),
        presence: presence::Presence::default(),
        login_limiter: auth::ratelimit::LoginLimiter::default(),
        encrypted,
        portal: false,
    };
    monitors::spawn(state.clone());
    presence::spawn_sweeper(state.clone());
    autoclose::spawn(state.clone());
    sla::spawn(state.clone());
    mail_in::spawn(state.clone());
    hooks_out::spawn(state.clone());
    recurring::spawn(state.clone());

    let api = Router::new()
        .route("/health", get(|| async { "ok" }))
        .nest("/auth", auth::router())
        .nest("/branding", branding::router())
        .nest("/tickets", tickets::router())
        .nest("/images", images::router())
        .nest("/attachments", attachments::router())
        .nest("/canned-responses", canned::router())
        .nest("/recurring-tickets", recurring::router())
        .nest("/reports", reports::router())
        .nest("/search", search::router())
        .nest("/contacts", contacts::router())
        .nest("/cis", cis::router())
        .nest("/ci-kinds", cis::kinds_router())
        .nest("/queues", queues::router())
        .nest("/preferences", preferences::router())
        .nest("/users", users::router())
        .nest("/account-settings", users::settings_router())
        .nest("/groups", groups::router())
        .nest("/oidc-providers", auth::oidc::admin_router())
        .nest("/smtp", smtp::router())
        .nest("/mail-in", mail_in::router())
        .nest("/outgoing-webhooks", hooks_out::router())
        .nest("/kb", kb::router())
        .nest("/kb-folders", kb::folders_router())
        .nest("/note-email", notes::settings_router())
        .nest("/ticket-settings", autoclose::settings_router())
        .nest("/priority", priority::router())
        .nest("/sla", sla::router())
        .nest("/portal-forms", portal::admin_router())
        .nest("/tokens", tokens::router())
        .nest("/service-accounts", tokens::accounts_router())
        .nest("/encryption", encryption::router())
        .nest("/monitors", monitors::router())
        .nest("/webhook-checks", webhooks::router())
        .nest("/webhooks", webhooks::receiver())
        .nest("/events", live::router())
        .nest("/notifications", notifications::router())
        .nest("/presence", presence::router())
        .layer(axum::middleware::from_fn_with_state(state.clone(), live::announce_writes))
        // Unknown API paths are a JSON 404, not the web app's page.
        .fallback(|| async { error::AppError::NotFound })
        .layer(axum::middleware::map_response(error::json_errors));

    // Serve the built Vue app; unknown paths fall back to index.html so the
    // client-side router can handle deep links like /tickets/TICK00001.
    let static_dir = &state.config.static_dir;
    let spa = ServeDir::new(static_dir).fallback(ServeFile::new(format!("{static_dir}/index.html")));

    let app = Router::new()
        .nest("/api", api)
        .fallback_service(spa)
        .layer(axum::middleware::from_fn(security::headers))
        // Like the default span, but without webhook tokens in the path.
        .layer(TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
            tracing::debug_span!("request", method = %req.method(), path = %security::loggable_path(req.uri().path()))
        }))
        .with_state(state.clone());

    // The service portal (portal.rs): its own port, session cookie and page,
    // and only the portal's API.
    if let Some(port) = state.config.portal_port {
        let pstate = AppState { portal: true, ..state.clone() };
        let papi = Router::new()
            .route("/health", get(|| async { "ok" }))
            .nest("/auth", auth::router())
            .nest("/branding", branding::router())
            .nest("/portal", portal::router())
            .fallback(|| async { error::AppError::NotFound })
            .layer(axum::middleware::map_response(error::json_errors));
        let page = ServeDir::new(static_dir)
            .append_index_html_on_directories(false)
            .fallback(ServeFile::new(format!("{static_dir}/portal.html")));
        let papp = Router::new()
            .nest("/api", papi)
            .fallback_service(page)
            .layer(axum::middleware::from_fn(security::headers))
            .layer(TraceLayer::new_for_http())
            .with_state(pstate);
        let paddr = format!("0.0.0.0:{port}");
        let plistener = tokio::net::TcpListener::bind(&paddr).await?;
        tracing::info!("Service portal listening on {paddr}");
        tokio::spawn(async move {
            if let Err(e) =
                axum::serve(plistener, papp.into_make_service_with_connect_info::<std::net::SocketAddr>()).await
            {
                tracing::error!("service portal stopped: {e}");
            }
        });
    }

    let addr = format!("0.0.0.0:{}", state.config.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("OneTicket listening on {addr}");
    // With the peer address, for rate-limiting sign-ins without a proxy.
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
