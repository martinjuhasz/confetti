//! Verschlüsselung der Geheimnisse mit XChaCha20-Poly1305 und einem Hauptschlüssel aus der Umgebung.

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use sqlx::SqlitePool;

const NONCE_LEN: usize = 24;
const CHECK_KEY: &str = "master_key_check";
const CHECK_TEXT: &[u8] = b"mopo";

/// Der Hauptschlüssel. Liegt nur im Arbeitsspeicher, nie in der Datenbank.
#[derive(Clone)]
pub struct MasterKey([u8; 32]);

// Eigenes Debug, damit der Schlüssel nie in ein Log gerät.
impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(***)")
    }
}

impl MasterKey {
    /// Liest 32 Bytes in Base64, wie sie `openssl rand -base64 32` erzeugt.
    pub fn from_base64(text: &str) -> Result<Self> {
        let bytes = STANDARD
            .decode(text.trim())
            .ok()
            .context("MOPO_MASTER_KEY ist kein gültiges Base64")?;
        let bytes: [u8; 32] = bytes
            .try_into()
            .ok()
            .context("MOPO_MASTER_KEY muss genau 32 Bytes lang sein (openssl rand -base64 32)")?;
        Ok(Self(bytes))
    }

    pub fn random() -> Self {
        Self(rand::random())
    }

    /// Kurzer Fingerabdruck eines Geheimnisses, um zwei Stände zu vergleichen, ohne den Wert zu kennen.
    /// Ohne den Hauptschlüssel lässt er sich weder berechnen noch durchprobieren.
    pub fn fingerprint(&self, context: &str, plaintext: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"mopo-fingerprint\0");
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

    /// Verschlüsselt `plaintext`. `context` bindet das Ergebnis an seinen Ort (zum Beispiel Payload
    /// und Feld), sodass ein Chiffrat nicht an eine andere Stelle kopiert werden kann.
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
            .context("Verschlüsseln fehlgeschlagen")?;
        let mut out = nonce.to_vec();
        out.extend(sealed);
        Ok(out)
    }

    pub fn open(&self, context: &str, sealed: &[u8]) -> Result<Vec<u8>> {
        ensure!(sealed.len() > NONCE_LEN, "Chiffrat ist zu kurz");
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
            .context(
                "Entschlüsseln fehlgeschlagen (falscher Hauptschlüssel oder beschädigte Daten)",
            )
    }

    /// Legt beim ersten Start einen Prüfwert ab und bricht später ab, wenn der Schlüssel nicht mehr
    /// zur Datenbank passt. So fällt ein vertauschter Schlüssel beim Start auf, nicht erst beim Ausliefern.
    pub async fn verify(&self, pool: &SqlitePool) -> Result<()> {
        let stored: Option<(Vec<u8>,)> = sqlx::query_as("SELECT value FROM meta WHERE key = ?")
            .bind(CHECK_KEY)
            .fetch_optional(pool)
            .await?;
        match stored {
            Some((value,)) => {
                if self.open(CHECK_KEY, &value).is_err() {
                    bail!(
                        "MOPO_MASTER_KEY passt nicht zu dieser Datenbank. Mit einem anderen Schlüssel \
                         sind die gespeicherten Passwörter nicht lesbar."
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

/// Zufällige UUID (Version 4) in Großbuchstaben, wie Apple sie in Profilen schreibt.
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
    fn hin_und_zurueck() {
        let key = MasterKey::random();
        let sealed = key.seal("payload:A:password", b"geheim").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"geheim"));
        assert_eq!(key.open("payload:A:password", &sealed).unwrap(), b"geheim");
    }

    #[test]
    fn gleiches_geheimnis_verschiedene_chiffrate() {
        let key = MasterKey::random();
        assert_ne!(key.seal("c", b"x").unwrap(), key.seal("c", b"x").unwrap());
    }

    #[test]
    fn falscher_schluessel_ort_oder_inhalt_scheitert() {
        let key = MasterKey::random();
        let mut sealed = key.seal("payload:A:password", b"geheim").unwrap();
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
    fn schluessel_format() {
        assert!(MasterKey::from_base64(&STANDARD.encode([7u8; 32])).is_ok());
        assert!(MasterKey::from_base64(&STANDARD.encode([7u8; 16])).is_err());
        assert!(MasterKey::from_base64("kein base64!").is_err());
        assert_eq!(format!("{:?}", MasterKey::random()), "MasterKey(***)");
    }

    #[tokio::test]
    async fn pruefwert_erkennt_fremden_schluessel() {
        let pool = crate::db::open_in_memory().await.unwrap();
        let key = MasterKey::random();
        key.verify(&pool).await.unwrap();
        key.verify(&pool).await.unwrap();
        assert!(MasterKey::random().verify(&pool).await.is_err());
    }

    #[test]
    fn uuid_form() {
        let u = new_uuid();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert_eq!(u, u.to_uppercase());
        assert_ne!(u, new_uuid());
    }
}
