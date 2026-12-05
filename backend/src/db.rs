//! Opening the database, and encryption at rest.
//!
//! OneTicket is built with SQLCipher, which opens unencrypted databases
//! exactly like SQLite. An encrypted database (tickets, notes, uploaded
//! images, the logo, settings: everything) uses its own key, `DATA_KEY` or
//! `data.key` next to the database (`crypto::DataKey`), separate from the
//! key that seals stored secrets.
//!
//! Whether the database is encrypted (`ENCRYPT_DATA`):
//!
//! - a new install is, unless `ENCRYPT_DATA=false`;
//! - an existing unencrypted one is encrypted in place on start when
//!   `ENCRYPT_DATA=true`, or when an admin chose "Encrypt now"
//!   (`app_settings.encryption_requested`, see encryption.rs); the original
//!   is replaced only once the encrypted copy has been checked;
//! - an encrypted one always opens with its key, and is re-keyed when
//!   `OLD_DATA_KEY` holds the key it is still on.

use std::{
    io::Read,
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{bail, Context};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePool, SqlitePoolOptions},
    ConnectOptions, Connection,
};

use crate::{config::Config, crypto::DataKey};

/// The first 16 bytes of every unencrypted SQLite database.
const PLAIN_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// Some(true) for an unencrypted database, Some(false) for anything else
/// (an encrypted one), None if there is no database yet.
fn is_plain(path: &Path) -> std::io::Result<Option<bool>> {
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut head = Vec::with_capacity(16);
    f.by_ref().take(16).read_to_end(&mut head)?;
    Ok(if head.is_empty() { None } else { Some(head == PLAIN_HEADER) })
}

/// SQLCipher's raw-key syntax (no key derivation: the key is already 256
/// random-derived bits), as an SQL string literal.
fn key_literal(hex: &str) -> String {
    format!("'x''{hex}'''")
}

fn options(path: &Path) -> anyhow::Result<SqliteConnectOptions> {
    Ok(SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?)
}

async fn open_with(path: &Path, hex: &str) -> anyhow::Result<SqliteConnection> {
    let mut conn = options(path)?.pragma("key", key_literal(hex)).connect().await?;
    // The key is only checked when the file is first read.
    sqlx::query("SELECT count(*) FROM sqlite_master").execute(&mut conn).await?;
    Ok(conn)
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Encrypts an unencrypted database: exports it to an encrypted copy, checks
/// the copy opens with the key and has every table, then replaces it.
async fn encrypt_in_place(path: &Path, hex: &str) -> anyhow::Result<()> {
    let tmp = sibling(path, ".encrypting");
    let _ = std::fs::remove_file(&tmp);
    let tables: i64 = {
        // (create_if_missing: ATTACH can only create the copy with it.)
        let mut conn = options(path)?.create_if_missing(true).connect().await?;
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&mut conn).await?;
        sqlx::query(&format!("ATTACH DATABASE ? AS encrypted KEY {}", key_literal(hex)))
            .bind(tmp.to_string_lossy().into_owned())
            .execute(&mut conn)
            .await?;
        sqlx::query("SELECT sqlcipher_export('encrypted')").execute(&mut conn).await?;
        sqlx::query("DETACH DATABASE encrypted").execute(&mut conn).await?;
        let n = sqlx::query_scalar("SELECT count(*) FROM sqlite_master").fetch_one(&mut conn).await?;
        conn.close().await?;
        n
    };
    let mut check = open_with(&tmp, hex).await.context("the encrypted copy doesn't open")?;
    let copied: i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_master").fetch_one(&mut check).await?;
    check.close().await?;
    if copied != tables || is_plain(&tmp)? != Some(false) {
        let _ = std::fs::remove_file(&tmp);
        bail!("encrypting the database failed its check ({copied} of {tables} tables); it was left unencrypted");
    }
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(sibling(path, suffix));
    }
    std::fs::rename(&tmp, path)?;
    tracing::warn!(
        "encrypted the database at {}; keep DATA_KEY / data.key safe: without it the data can't be read. \
         Backups made before this are not encrypted",
        path.display()
    );
    Ok(())
}

/// Key rotation: re-keys a database still on the old key.
async fn rekey(path: &Path, old_hex: &str, new_hex: &str) -> anyhow::Result<()> {
    if let Ok(conn) = open_with(path, new_hex).await {
        conn.close().await?;
        return Ok(());
    }
    let mut conn = open_with(path, old_hex)
        .await
        .context("the database opens with neither DATA_KEY nor OLD_DATA_KEY")?;
    sqlx::query("PRAGMA journal_mode = DELETE").execute(&mut conn).await?;
    sqlx::query(&format!("PRAGMA rekey = {}", key_literal(new_hex))).execute(&mut conn).await?;
    conn.close().await?;
    tracing::warn!("re-encrypted the database with the new DATA_KEY; OLD_DATA_KEY can now be removed");
    Ok(())
}

/// Whether an admin asked to encrypt this unencrypted database (read
/// before migrating, so the table may not exist yet).
async fn encryption_requested(path: &Path) -> bool {
    let Ok(opts) = options(path) else { return false };
    let Ok(mut conn) = opts.read_only(true).connect().await else { return false };
    let r: Option<i64> =
        sqlx::query_scalar("SELECT encryption_requested FROM app_settings WHERE id = 1").fetch_optional(&mut conn).await.ok().flatten();
    let _ = conn.close().await;
    r == Some(1)
}

/// Opens (creating if needed) and migrates the database; also says whether
/// it is encrypted.
pub async fn connect(config: &Config) -> anyhow::Result<(SqlitePool, bool)> {
    let db_path = config.db_path.as_str();
    let path = Path::new(db_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let key_path = path.with_file_name("data.key");
    let state = is_plain(path)?;
    let encrypt = match state {
        None => config.encrypt_data.unwrap_or(true),
        Some(true) => match config.encrypt_data {
            Some(on) => on,
            None => encryption_requested(path).await,
        },
        Some(false) => {
            if config.encrypt_data == Some(false) {
                tracing::warn!("ENCRYPT_DATA=false, but {db_path} is encrypted: opening it encrypted");
            }
            true
        }
    };
    let mut opts = options(path)?.create_if_missing(true).foreign_keys(true).journal_mode(SqliteJournalMode::Wal);
    if encrypt {
        let key = match state {
            Some(false) => DataKey::existing(config.data_key.as_deref(), &key_path)?.with_context(|| {
                format!("{db_path} is encrypted, but there is no DATA_KEY and no {}", key_path.display())
            })?,
            _ => DataKey::load_or_create(config.data_key.as_deref(), &key_path)?,
        };
        match state {
            Some(true) => encrypt_in_place(path, &key.hex()).await?,
            Some(false) => {
                if let Some(old) = config.old_data_key.as_deref() {
                    rekey(path, &DataKey::from_base64(old).context("OLD_DATA_KEY")?.hex(), &key.hex()).await?;
                }
            }
            None => {}
        }
        opts = opts.pragma("key", key_literal(&key.hex()));
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(opts)
        .await
        .with_context(|| match encrypt {
            true => format!("could not open {db_path}: is DATA_KEY / data.key the key it was encrypted with?"),
            false => format!("could not open {db_path}"),
        })?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    if encrypt {
        sqlx::query("UPDATE app_settings SET encryption_requested = 0 WHERE id = 1").execute(&pool).await?;
    }
    tracing::info!("database ready at {db_path}{}", if encrypt { " (encrypted)" } else { "" });
    Ok((pool, encrypt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD as B64, Engine};

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("oneticket-db-test-{}-{}", std::process::id(), crate::auth::session::random_token(4)));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("oneticket.db")
    }

    fn config(path: &Path, encrypt: Option<bool>, key: Option<u8>, old: Option<u8>) -> Config {
        let mut c = Config::for_tests();
        c.db_path = path.to_str().unwrap().into();
        c.encrypt_data = encrypt;
        c.data_key = key.map(|k| B64.encode([k; 32]));
        c.old_data_key = old.map(|k| B64.encode([k; 32]));
        c
    }

    async fn titles(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar("SELECT title FROM tickets ORDER BY id").fetch_all(pool).await.unwrap()
    }

    #[tokio::test]
    async fn new_installs_are_encrypted_with_a_generated_data_key() {
        let path = scratch();
        let (pool, encrypted) = connect(&config(&path, None, None, None)).await.unwrap();
        assert!(encrypted);
        pool.close().await;
        assert_eq!(is_plain(&path).unwrap(), Some(false));
        assert!(path.with_file_name("data.key").exists());
        assert!(!path.with_file_name("secret.key").exists());
        // It opens again with data.key, whatever ENCRYPT_DATA now says.
        let (pool, encrypted) = connect(&config(&path, Some(false), None, None)).await.unwrap();
        assert!(encrypted);
        pool.close().await;
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn existing_plain_database_waits_for_a_request_then_encrypts_and_rotates() {
        let path = scratch();
        // An install from before: unencrypted.
        let (pool, encrypted) = connect(&config(&path, Some(false), None, None)).await.unwrap();
        assert!(!encrypted);
        sqlx::query("INSERT INTO tickets (title) VALUES ('Printer')").execute(&pool).await.unwrap();
        pool.close().await;

        // ENCRYPT_DATA unset: stays unencrypted until an admin asks.
        let (pool, encrypted) = connect(&config(&path, None, Some(1), None)).await.unwrap();
        assert!(!encrypted);
        sqlx::query("UPDATE app_settings SET encryption_requested = 1").execute(&pool).await.unwrap();
        pool.close().await;
        let (pool, encrypted) = connect(&config(&path, None, Some(1), None)).await.unwrap();
        assert!(encrypted);
        assert_eq!(titles(&pool).await, ["Printer"]);
        let asked: i64 = sqlx::query_scalar("SELECT encryption_requested FROM app_settings").fetch_one(&pool).await.unwrap();
        assert_eq!(asked, 0);
        pool.close().await;
        assert!(!std::fs::read(&path).unwrap().windows(7).any(|w| w == b"Printer"));

        // Wrong key, or no key at all: refused.
        assert!(connect(&config(&path, None, Some(2), None)).await.is_err());
        let err = connect(&config(&path, None, None, None)).await.unwrap_err().to_string();
        assert!(err.contains("DATA_KEY"), "{err}");

        // Rotation with OLD_DATA_KEY, then the new key alone.
        let (pool, _) = connect(&config(&path, None, Some(2), Some(1))).await.unwrap();
        assert_eq!(titles(&pool).await, ["Printer"]);
        pool.close().await;
        let (pool, _) = connect(&config(&path, None, Some(2), Some(1))).await.unwrap(); // a no-op now
        pool.close().await;
        assert!(connect(&config(&path, None, Some(1), None)).await.is_err());
        let (pool, _) = connect(&config(&path, None, Some(2), None)).await.unwrap();
        assert_eq!(titles(&pool).await, ["Printer"]);
        pool.close().await;
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[tokio::test]
    async fn encrypt_data_true_encrypts_an_existing_database_at_once() {
        let path = scratch();
        let (pool, _) = connect(&config(&path, Some(false), None, None)).await.unwrap();
        pool.close().await;
        let (pool, encrypted) = connect(&config(&path, Some(true), Some(3), None)).await.unwrap();
        assert!(encrypted);
        pool.close().await;
        assert_eq!(is_plain(&path).unwrap(), Some(false));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
