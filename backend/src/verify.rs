//! `oneticket verify`: checks a database, typically a restored backup, the
//! way OneTicket would use it, then exits. Run it on a copy: like a normal
//! start it migrates the database (and encrypts or re-keys it if the
//! settings say so).
//!
//! It checks that the database opens with the configured keys, passes
//! SQLite's integrity check, and that the secrets sealed in it (the SMTP
//! password, OIDC provider settings) open with SECRET_KEY / secret.key. It
//! prints how many rows the main tables hold, to compare with the source.

use anyhow::bail;

use crate::{config::Config, crypto::SecretBox};

/// Tables whose row counts are printed, with a label.
const COUNTS: &[(&str, &str)] = &[
    ("tickets", "tickets"),
    ("ticket_notes", "notes"),
    ("ticket_events", "history entries"),
    ("note_images", "images"),
    ("contacts", "contacts"),
    ("cis", "configuration items"),
    ("users", "users"),
    ("groups", "groups"),
    ("oidc_providers", "OIDC providers"),
];

pub async fn run(config: &Config, secrets: &SecretBox, old_secrets: Option<&SecretBox>) -> anyhow::Result<()> {
    if !std::path::Path::new(&config.db_path).exists() {
        bail!("{} does not exist", config.db_path);
    }
    let (db, encrypted) = crate::db::connect(config).await?;
    if let Some(old) = old_secrets {
        crate::smtp::rekey(&db, old, secrets).await?;
        crate::mail_in::rekey(&db, old, secrets).await?;
        crate::hooks_out::rekey(&db, old, secrets).await?;
        crate::auth::oidc::rekey(&db, old, secrets).await?;
    }
    crate::auth::oidc::seal_existing(&db, secrets).await?;

    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check").fetch_one(&db).await?;
    let migration: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations").fetch_one(&db).await?;
    println!("database      {} ({})", config.db_path, if encrypted { "encrypted" } else { "NOT encrypted" });
    println!("integrity     {integrity}");
    println!("migration     {migration}");
    for (table, label) in COUNTS {
        let n: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}")).fetch_one(&db).await?;
        println!("{label:<22}{n}");
    }

    let mut problems = Vec::new();
    if integrity != "ok" {
        problems.push(format!("integrity check: {integrity}"));
    }
    let smtp: Option<String> =
        sqlx::query_scalar("SELECT password_enc FROM smtp_settings WHERE id = 1").fetch_optional(&db).await?.flatten();
    match smtp.map(|s| secrets.decrypt(&s)) {
        None => println!("SMTP password none stored"),
        Some(Ok(_)) => println!("SMTP password opens"),
        Some(Err(_)) => problems.push("the SMTP password doesn't open with SECRET_KEY / secret.key".into()),
    }
    match crate::auth::oidc::open_all(&db, secrets).await {
        Ok(n) => println!("OIDC settings {n} open"),
        Err(e) => problems.push(format!("OIDC provider settings: {e:#}")),
    }
    db.close().await;
    if !problems.is_empty() {
        bail!("{}", problems.join("; "));
    }
    println!("OK");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD as B64, Engine};

    #[tokio::test]
    async fn passes_a_good_copy_and_fails_without_the_secrets_key() {
        let dir = std::env::temp_dir()
            .join(format!("oneticket-verify-test-{}-{}", std::process::id(), crate::auth::session::random_token(4)));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = Config::for_tests();
        config.db_path = dir.join("oneticket.db").to_str().unwrap().into();
        config.data_key = Some(B64.encode([5; 32]));
        let secrets = SecretBox::from_key(&[6; 32]).unwrap();

        // Missing database: refused, not created.
        assert!(run(&config, &secrets, None).await.is_err());
        assert!(!dir.join("oneticket.db").exists());

        let (db, _) = crate::db::connect(&config).await.unwrap();
        sqlx::query("INSERT INTO tickets (title) VALUES ('Printer')").execute(&db).await.unwrap();
        sqlx::query("UPDATE smtp_settings SET password_enc = ? WHERE id = 1")
            .bind(secrets.encrypt("pw").unwrap())
            .execute(&db)
            .await
            .unwrap();
        db.close().await;

        run(&config, &secrets, None).await.unwrap();
        let other = SecretBox::from_key(&[9; 32]).unwrap();
        let err = run(&config, &other, None).await.unwrap_err().to_string();
        assert!(err.contains("SMTP password"), "{err}");
        // With the old key as OLD_SECRET_KEY it is re-sealed and passes.
        run(&config, &other, Some(&secrets)).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
