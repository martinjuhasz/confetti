//! Encryption of the secrets with XChaCha20-Poly1305 and a master key from the environment.

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use sqlx::SqlitePool;

const NONCE_LEN: usize = 24;
const CHECK_KEY: &str = "master_key_check";
const CHECK_TEXT: &[u8] = b"confetti";

/// The master key. Held in memory only, never in the database.
#[derive(Clone)]
pub struct MasterKey([u8; 32]);

// Custom Debug, so the key never ends up in a log.
impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(***)")
    }
}

impl MasterKey {
    /// Reads 32 bytes in Base64, as produced by `openssl rand -base64 32`.
    pub fn from_base64(text: &str) -> Result<Self> {
        let bytes = STANDARD
            .decode(text.trim())
            .ok()
            .context("CONFETTI_MASTER_KEY is not valid Base64")?;
        let bytes: [u8; 32] = bytes.try_into().ok().context(
            "CONFETTI_MASTER_KEY must be exactly 32 bytes long (openssl rand -base64 32)",
        )?;
        Ok(Self(bytes))
    }

    pub fn random() -> Self {
        Self(rand::random())
    }

    /// Short fingerprint of a secret, to compare two states without knowing the value.
    /// Without the master key it can neither be computed nor brute-forced.
    pub fn fingerprint(&self, context: &str, plaintext: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"confetti-fingerprint\0");
        hash.update(self.0);
        hash.update((context.len() as u64).to_be_bytes());
        hash.update(context.as_bytes());
        hash.update(plaintext);
        hash.finalize()[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&self.0.into())
    }

    /// Encrypts `plaintext`. `context` ties the result to its place (for example payload and field),
    /// so a ciphertext cannot be copied to another place.
    pub fn seal(&self, context: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
        let nonce: [u8; NONCE_LEN] = rand::random();
        let sealed = self
            .cipher()
            .encrypt(
                &nonce.into(),
                Payload {
                    msg: plaintext,
                    aad: context.as_bytes(),
                },
            )
            .ok()
            .context("encryption failed")?;
        let mut out = nonce.to_vec();
        out.extend(sealed);
        Ok(out)
    }

    pub fn open(&self, context: &str, sealed: &[u8]) -> Result<Vec<u8>> {
        ensure!(sealed.len() > NONCE_LEN, "ciphertext is too short");
        let (nonce, body) = sealed.split_at(NONCE_LEN);
        let nonce: [u8; NONCE_LEN] = nonce.try_into()?;
        self.cipher()
            .decrypt(
                &nonce.into(),
                Payload {
                    msg: body,
                    aad: context.as_bytes(),
                },
            )
            .ok()
            .context("decryption failed (wrong master key or damaged data)")
    }

    /// Stores a check value on the first start and later aborts when the key no longer matches the
    /// database. That way a swapped key is noticed at startup, not only when a profile is delivered.
    pub async fn verify(&self, pool: &SqlitePool) -> Result<()> {
        let stored: Option<(Vec<u8>,)> = sqlx::query_as("SELECT value FROM meta WHERE key = ?")
            .bind(CHECK_KEY)
            .fetch_optional(pool)
            .await?;
        match stored {
            Some((value,)) => {
                if self.open(CHECK_KEY, &value).is_err() {
                    bail!(
                        "CONFETTI_MASTER_KEY does not match this database. The stored passwords cannot be \
                         read with a different key."
                    );
                }
            }
            None => {
                sqlx::query("INSERT INTO meta (key, value) VALUES (?, ?)")
                    .bind(CHECK_KEY)
                    .bind(self.seal(CHECK_KEY, CHECK_TEXT)?)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }
}

/// Random UUID (version 4) in upper case, the way Apple writes them in profiles.
pub fn new_uuid() -> String {
    let mut b: [u8; 16] = rand::random();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let key = MasterKey::random();
        let sealed = key.seal("payload:A:password", b"secret").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(key.open("payload:A:password", &sealed).unwrap(), b"secret");
    }

    #[test]
    fn same_secret_different_ciphertexts() {
        let key = MasterKey::random();
        assert_ne!(key.seal("c", b"x").unwrap(), key.seal("c", b"x").unwrap());
    }

    #[test]
    fn wrong_key_place_or_content_fails() {
        let key = MasterKey::random();
        let mut sealed = key.seal("payload:A:password", b"secret").unwrap();
        assert!(
            MasterKey::random()
                .open("payload:A:password", &sealed)
                .is_err()
        );
        assert!(key.open("payload:B:password", &sealed).is_err());
        *sealed.last_mut().unwrap() ^= 1;
        assert!(key.open("payload:A:password", &sealed).is_err());
        assert!(key.open("c", &[0; 10]).is_err());
    }

    #[test]
    fn key_format() {
        assert!(MasterKey::from_base64(&STANDARD.encode([7u8; 32])).is_ok());
        assert!(MasterKey::from_base64(&STANDARD.encode([7u8; 16])).is_err());
        assert!(MasterKey::from_base64("not base64!").is_err());
        assert_eq!(format!("{:?}", MasterKey::random()), "MasterKey(***)");
    }

    #[tokio::test]
    async fn check_value_detects_foreign_key() {
        let pool = crate::db::open_in_memory().await.unwrap();
        let key = MasterKey::random();
        key.verify(&pool).await.unwrap();
        key.verify(&pool).await.unwrap();
        assert!(MasterKey::random().verify(&pool).await.is_err());
    }

    #[test]
    fn uuid_shape() {
        let u = new_uuid();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert_eq!(u, u.to_uppercase());
        assert_ne!(u, new_uuid());
    }
}
