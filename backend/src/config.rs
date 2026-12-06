use anyhow::Context;

pub struct Config {
    pub port: u16,
    /// The service portal's port inside the container (PORTAL_PORT,
    /// default 8480); None (PORTAL_PORT=off or 0) serves no portal.
    pub portal_port: Option<u16>,
    /// The portal's public address (PORTAL_PUBLIC_URL), for its OIDC
    /// callback; else worked out from the proxy's headers.
    pub portal_public_url: Option<String>,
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
    /// The previous SECRET_KEY, base64, for rotating it (smtp.rs).
    pub old_secret_key: Option<String>,
    /// ENCRYPT_DATA: Some(true) encrypts the database, Some(false) never
    /// does, None (unset) encrypts new installs and lets an admin choose for
    /// an existing unencrypted one (db.rs, encryption.rs).
    pub encrypt_data: Option<bool>,
    /// The database key, base64 (else data.key next to the database).
    pub data_key: Option<String>,
    /// The previous database key, for rotating it.
    pub old_data_key: Option<String>,
    /// BACKUP_KEEP: how many pre-migration backups to keep in
    /// `<data dir>/backups/` (default 10; 0 turns the backups off).
    pub backup_keep: usize,
    /// ONETICKET_TITLE: the instance's title, overriding the one set in
    /// Settings (see branding.rs).
    pub title: Option<String>,
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| default.to_string())
}

impl Config {
    /// Everything off or empty, for tests to adjust.
    #[cfg(test)]
    pub fn for_tests() -> Self {
        Config {
            port: 0,
            portal_port: None,
            portal_public_url: None,
            db_path: String::new(),
            static_dir: String::new(),
            cookie_secure: false,
            session_days: 1,
            public_url: None,
            admin_username: None,
            admin_password: None,
            secret_key: None,
            old_secret_key: None,
            encrypt_data: None,
            data_key: None,
            old_data_key: None,
            backup_keep: 10,
            title: None,
        }
    }

    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            port: env_or("PORT", "8470").parse().context("PORT must be a number")?,
            portal_port: match env_or("PORTAL_PORT", "8480").trim() {
                "" | "0" | "off" | "false" => None,
                p => Some(p.parse().context("PORTAL_PORT must be a number, or off")?),
            },
            portal_public_url: std::env::var("PORTAL_PUBLIC_URL").ok().filter(|v| !v.is_empty()),
            db_path: env_or("DB_PATH", "/data/oneticket.db"),
            static_dir: env_or("STATIC_DIR", "/app/static"),
            cookie_secure: matches!(env_or("COOKIE_SECURE", "true").as_str(), "1" | "true" | "yes"),
            session_days: env_or("SESSION_DAYS", "30").parse().context("SESSION_DAYS must be a number")?,
            public_url: std::env::var("PUBLIC_URL").ok().filter(|v| !v.is_empty()),
            admin_username: std::env::var("ADMIN_USERNAME").ok().filter(|v| !v.is_empty()),
            admin_password: std::env::var("ADMIN_PASSWORD").ok().filter(|v| !v.is_empty()),
            secret_key: std::env::var("SECRET_KEY").ok().filter(|v| !v.is_empty()),
            old_secret_key: std::env::var("OLD_SECRET_KEY").ok().filter(|v| !v.is_empty()),
            encrypt_data: std::env::var("ENCRYPT_DATA").ok().filter(|v| !v.is_empty()).map(|v| matches!(v.as_str(), "1" | "true" | "yes")),
            data_key: std::env::var("DATA_KEY").ok().filter(|v| !v.is_empty()),
            old_data_key: std::env::var("OLD_DATA_KEY").ok().filter(|v| !v.is_empty()),
            backup_keep: std::env::var("BACKUP_KEEP").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(10),
            title: std::env::var("ONETICKET_TITLE").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()),
        })
    }
}
