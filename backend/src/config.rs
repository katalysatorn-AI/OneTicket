use anyhow::Context;

pub struct Config {
    pub port: u16,
    pub db_path: String,
    pub static_dir: String,
    /// Set the `Secure` flag on the session cookie. Should be true behind an
    /// HTTPS reverse proxy; false only for plain-HTTP local testing.
    pub cookie_secure: bool,
    pub session_days: i64,
    /// Public base URL (e.g. https://tickets.example.com), used to build the
    /// OIDC redirect URI. If unset, it's taken from X-Forwarded-* / Host.
    pub public_url: Option<String>,
    pub admin_username: Option<String>,
    pub admin_password: Option<String>,
    /// Base64 32-byte key for encrypting stored secrets. If unset, a key file
    /// next to the database is used (see crypto.rs).
    pub secret_key: Option<String>,
    /// The previous SECRET_KEY, base64, for rotating the key (db.rs, smtp.rs).
    pub old_secret_key: Option<String>,
    /// Encrypt the whole database (SQLCipher) with a key from SECRET_KEY.
    pub encrypt_data: bool,
    /// ONETICKET_TITLE: the instance's title, overriding the one set in
    /// Settings (see branding.rs).
    pub title: Option<String>,
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| default.to_string())
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            port: env_or("PORT", "8470").parse().context("PORT must be a number")?,
            db_path: env_or("DB_PATH", "/data/oneticket.db"),
            static_dir: env_or("STATIC_DIR", "/app/static"),
            cookie_secure: matches!(env_or("COOKIE_SECURE", "true").as_str(), "1" | "true" | "yes"),
            session_days: env_or("SESSION_DAYS", "30").parse().context("SESSION_DAYS must be a number")?,
            public_url: std::env::var("PUBLIC_URL").ok().filter(|v| !v.is_empty()),
            admin_username: std::env::var("ADMIN_USERNAME").ok().filter(|v| !v.is_empty()),
            admin_password: std::env::var("ADMIN_PASSWORD").ok().filter(|v| !v.is_empty()),
            secret_key: std::env::var("SECRET_KEY").ok().filter(|v| !v.is_empty()),
            old_secret_key: std::env::var("OLD_SECRET_KEY").ok().filter(|v| !v.is_empty()),
            encrypt_data: matches!(env_or("ENCRYPT_DATA", "false").as_str(), "1" | "true" | "yes"),
            title: std::env::var("ONETICKET_TITLE").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()),
        })
    }
}
