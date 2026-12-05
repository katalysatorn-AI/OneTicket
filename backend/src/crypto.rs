//! Encryption for secrets stored in the database (e.g. the SMTP password).
//!
//! Secrets are sealed with XChaCha20-Poly1305 under a 32-byte app key. The key
//! comes from `SECRET_KEY` (base64, 32 bytes) if set; otherwise one is
//! generated on first start and kept in `secret.key` next to the database,
//! readable only by the app user. Keep that file (or the env var) with your
//! backups: without it stored secrets can't be decrypted and must be re-entered.

use std::{io::Write, path::Path};

use anyhow::{bail, Context};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    XChaCha20Poly1305, XNonce,
};

const NONCE_LEN: usize = 24;

#[derive(Clone)]
pub struct SecretBox {
    cipher: XChaCha20Poly1305,
    key: [u8; 32],
}

impl SecretBox {
    pub fn from_key(key: &[u8]) -> anyhow::Result<Self> {
        if key.len() != 32 {
            bail!("secret key must be 32 bytes, got {}", key.len());
        }
        Ok(Self {
            cipher: XChaCha20Poly1305::new_from_slice(key).expect("length checked"),
            key: key.try_into().expect("length checked"),
        })
    }

    /// From a base64 key, e.g. OLD_SECRET_KEY.
    pub fn from_base64(k: &str) -> anyhow::Result<Self> {
        Self::from_key(&B64.decode(k.trim()).context("the key must be base64")?)
    }

    /// The database's SQLCipher key (ENCRYPT_DATA), as hex: derived from the
    /// app key, so it is never the same key as the one sealing secrets.
    pub fn database_key(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(b"oneticket database key v1\0");
        h.update(self.key);
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Load the key from `SECRET_KEY`, or from (creating if needed) `key_path`.
    pub fn load(env_key: Option<&str>, key_path: &Path) -> anyhow::Result<Self> {
        if let Some(k) = env_key {
            let key = B64.decode(k.trim()).context("SECRET_KEY must be base64")?;
            return Self::from_key(&key);
        }
        if key_path.exists() {
            let key = B64
                .decode(std::fs::read_to_string(key_path)?.trim())
                .with_context(|| format!("{} is not valid base64", key_path.display()))?;
            return Self::from_key(&key);
        }
        let key = XChaCha20Poly1305::generate_key(&mut OsRng);
        write_private(key_path, B64.encode(key).as_bytes())
            .with_context(|| format!("could not write {}", key_path.display()))?;
        tracing::warn!("generated a new secret key at {}; back it up with the database", key_path.display());
        Self::from_key(&key)
    }

    pub fn encrypt(&self, plaintext: &str) -> anyhow::Result<String> {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ct = self.cipher.encrypt(&nonce, plaintext.as_bytes()).map_err(|_| anyhow::anyhow!("encryption failed"))?;
        let mut out = nonce.to_vec();
        out.extend_from_slice(&ct);
        Ok(B64.encode(out))
    }

    pub fn decrypt(&self, sealed: &str) -> anyhow::Result<String> {
        let raw = B64.decode(sealed).context("stored secret is not base64")?;
        if raw.len() < NONCE_LEN {
            bail!("stored secret is too short");
        }
        let (nonce, ct) = raw.split_at(NONCE_LEN);
        let pt = self
            .cipher
            .decrypt(XNonce::from_slice(nonce), ct)
            .map_err(|_| anyhow::anyhow!("could not decrypt stored secret (was the secret key changed?)"))?;
        Ok(String::from_utf8(pt)?)
    }
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let b = SecretBox::from_key(&[7u8; 32]).unwrap();
        let sealed = b.encrypt("hunter2").unwrap();
        assert_ne!(sealed, "hunter2");
        assert_eq!(b.decrypt(&sealed).unwrap(), "hunter2");
        // Fresh nonce each time.
        assert_ne!(sealed, b.encrypt("hunter2").unwrap());
    }

    #[test]
    fn wrong_key_fails() {
        let a = SecretBox::from_key(&[1u8; 32]).unwrap();
        let b = SecretBox::from_key(&[2u8; 32]).unwrap();
        assert!(b.decrypt(&a.encrypt("x").unwrap()).is_err());
    }
}
