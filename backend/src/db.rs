//! Opening the database, and encryption at rest (`ENCRYPT_DATA`).
//!
//! OneTicket is built with SQLCipher, which opens unencrypted databases
//! exactly like SQLite. With `ENCRYPT_DATA=true` the whole database file
//! (tickets, notes, uploaded images, the logo, settings) is encrypted with a
//! key derived from `SECRET_KEY` / `secret.key` (`SecretBox::database_key`):
//!
//! - an unencrypted database is encrypted in place on start, and only
//!   replaced once the encrypted copy has been checked;
//! - with `OLD_SECRET_KEY` set, a database still on the old key is re-keyed;
//! - an encrypted database without `ENCRYPT_DATA` refuses to start, rather
//!   than starting empty.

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

use crate::crypto::SecretBox;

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
        "encrypted the database at {}; keep SECRET_KEY / secret.key safe: without it the data can't be read. \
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
        .context("the database opens with neither SECRET_KEY nor OLD_SECRET_KEY")?;
    sqlx::query("PRAGMA journal_mode = DELETE").execute(&mut conn).await?;
    sqlx::query(&format!("PRAGMA rekey = {}", key_literal(new_hex))).execute(&mut conn).await?;
    conn.close().await?;
    tracing::warn!("re-encrypted the database with the new SECRET_KEY; OLD_SECRET_KEY can now be removed");
    Ok(())
}

/// Opens (creating if needed) and migrates the database. `encrypt`: the key
/// to encrypt it with (ENCRYPT_DATA); `old`: the previous key (OLD_SECRET_KEY).
pub async fn connect(db_path: &str, encrypt: Option<&SecretBox>, old: Option<&SecretBox>) -> anyhow::Result<SqlitePool> {
    let path = Path::new(db_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut opts = options(path)?.create_if_missing(true).foreign_keys(true).journal_mode(SqliteJournalMode::Wal);
    match (encrypt, is_plain(path)?) {
        (None, Some(false)) => {
            bail!("{db_path} is encrypted: set ENCRYPT_DATA=true, with the SECRET_KEY it was encrypted with")
        }
        (None, _) => {}
        (Some(key), state) => {
            let hex = key.database_key();
            match state {
                Some(true) => encrypt_in_place(path, &hex).await?,
                Some(false) => {
                    if let Some(old) = old {
                        rekey(path, &old.database_key(), &hex).await?;
                    }
                }
                None => {}
            }
            opts = opts.pragma("key", key_literal(&hex));
        }
    }
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(opts)
        .await
        .with_context(|| match encrypt {
            Some(_) => format!("could not open {db_path}: is SECRET_KEY the key it was encrypted with?"),
            None => format!("could not open {db_path}"),
        })?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    tracing::info!("database ready at {db_path}{}", if encrypt.is_some() { " (encrypted)" } else { "" });
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oneticket-db-test-{}-{}", std::process::id(), crate::auth::session::random_token(4)));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("oneticket.db")
    }

    async fn titles(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar("SELECT title FROM tickets ORDER BY id").fetch_all(pool).await.unwrap()
    }

    #[tokio::test]
    async fn encrypts_in_place_refuses_without_key_and_rotates() {
        let path = scratch();
        let p = path.to_str().unwrap();
        let k1 = SecretBox::from_key(&[1u8; 32]).unwrap();
        let k2 = SecretBox::from_key(&[2u8; 32]).unwrap();

        // Unencrypted, as before.
        let pool = connect(p, None, None).await.unwrap();
        sqlx::query("INSERT INTO tickets (title) VALUES ('Printer')").execute(&pool).await.unwrap();
        pool.close().await;
        assert_eq!(is_plain(&path).unwrap(), Some(true));

        // ENCRYPT_DATA: encrypted in place, data kept.
        let pool = connect(p, Some(&k1), None).await.unwrap();
        assert_eq!(titles(&pool).await, ["Printer"]);
        pool.close().await;
        assert_eq!(is_plain(&path).unwrap(), Some(false));
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"Printer"));

        // Without ENCRYPT_DATA, or with another key: refused.
        assert!(connect(p, None, None).await.unwrap_err().to_string().contains("ENCRYPT_DATA"));
        assert!(connect(p, Some(&k2), None).await.is_err());

        // Rotation: OLD_SECRET_KEY re-keys, then the new key alone opens it.
        let pool = connect(p, Some(&k2), Some(&k1)).await.unwrap();
        assert_eq!(titles(&pool).await, ["Printer"]);
        pool.close().await;
        let pool = connect(p, Some(&k2), Some(&k1)).await.unwrap(); // still set: a no-op
        pool.close().await;
        assert!(connect(p, Some(&k1), None).await.is_err());
        let pool = connect(p, Some(&k2), None).await.unwrap();
        assert_eq!(titles(&pool).await, ["Printer"]);
        pool.close().await;

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn database_key_differs_from_the_app_key_and_per_key() {
        let k1 = SecretBox::from_key(&[1u8; 32]).unwrap();
        let k2 = SecretBox::from_key(&[2u8; 32]).unwrap();
        assert_eq!(k1.database_key().len(), 64);
        assert_ne!(k1.database_key(), k2.database_key());
        assert_ne!(k1.database_key(), "01".repeat(32));
    }
}
