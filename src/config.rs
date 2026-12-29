//! Einstellungen aus Umgebungsvariablen (`MOPO_*`).

use std::{env, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail};
use url::Url;

use crate::crypto::MasterKey;

#[derive(Clone, Debug)]
pub struct Config {
    pub listen: SocketAddr,
    pub data_dir: PathBuf,
    /// Adresse, unter der Browser und Geräte den Dienst erreichen, ohne Schrägstrich am Ende.
    pub public_url: Url,
    pub oidc: OidcConfig,
    /// Schlüssel für die gespeicherten Passwörter; nur aus der Umgebung, nie in der Datenbank.
    pub master_key: MasterKey,
}

#[derive(Clone)]
pub struct OidcConfig {
    pub issuer: String,
    pub client_id: String,
    /// Leer bei öffentlichen Clients, die nur PKCE nutzen.
    pub client_secret: Option<String>,
    pub scopes: Vec<String>,
    /// Name des Claims mit den Gruppen des Nutzers.
    pub groups_claim: String,
    /// Wer in dieser Gruppe ist, wird Admin; alle anderen sind Leser.
    pub admin_group: String,
}

// Eigenes Debug, damit das Client-Secret nie in ein Log gerät.
impl std::fmt::Debug for OidcConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OidcConfig")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("client_secret", &self.client_secret.as_ref().map(|_| "***"))
            .field("scopes", &self.scopes)
            .field("groups_claim", &self.groups_claim)
            .field("admin_group", &self.admin_group)
            .finish()
    }
}

fn var(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn required(name: &str) -> Result<String> {
    var(name).with_context(|| format!("Umgebungsvariable {name} fehlt"))
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let listen = var("MOPO_LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into());
        let listen = listen
            .parse()
            .with_context(|| format!("MOPO_LISTEN ist keine Adresse: {listen}"))?;

        let public_url = parse_public_url(&required("MOPO_PUBLIC_URL")?)?;

        Ok(Self {
            listen,
            data_dir: var("MOPO_DATA_DIR")
                .unwrap_or_else(|| "./data".into())
                .into(),
            public_url,
            master_key: MasterKey::from_base64(&required("MOPO_MASTER_KEY")?)?,
            oidc: OidcConfig {
                issuer: required("MOPO_OIDC_ISSUER")?,
                client_id: required("MOPO_OIDC_CLIENT_ID")?,
                client_secret: var("MOPO_OIDC_CLIENT_SECRET"),
                scopes: var("MOPO_OIDC_SCOPES")
                    .unwrap_or_else(|| "openid profile email groups".into())
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect(),
                groups_claim: var("MOPO_OIDC_GROUPS_CLAIM").unwrap_or_else(|| "groups".into()),
                admin_group: var("MOPO_OIDC_ADMIN_GROUP").unwrap_or_else(|| "mopo-admins".into()),
            },
        })
    }

    pub fn is_https(&self) -> bool {
        self.public_url.scheme() == "https"
    }

    /// Herkunft (`scheme://host[:port]`), gegen die der Origin-Header geprüft wird.
    pub fn public_origin(&self) -> String {
        self.public_url.origin().ascii_serialization()
    }

    pub fn redirect_url(&self) -> String {
        format!("{}/auth/callback", self.public_origin())
    }
}

pub fn parse_public_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).with_context(|| format!("MOPO_PUBLIC_URL ist keine URL: {raw}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("MOPO_PUBLIC_URL muss mit http:// oder https:// beginnen: {raw}");
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        bail!("MOPO_PUBLIC_URL darf keinen Pfad enthalten: {raw}");
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_url_ohne_pfad() {
        assert!(parse_public_url("https://mopo.example.org").is_ok());
        assert!(parse_public_url("http://localhost:8080/").is_ok());
        assert!(parse_public_url("https://mopo.example.org/app").is_err());
        assert!(parse_public_url("ftp://mopo.example.org").is_err());
        assert!(parse_public_url("mopo.example.org").is_err());
    }

    #[test]
    fn debug_zeigt_kein_secret() {
        let oidc = OidcConfig {
            issuer: "https://id.example.org".into(),
            client_id: "mopo".into(),
            client_secret: Some("streng-geheim".into()),
            scopes: vec![],
            groups_claim: "groups".into(),
            admin_group: "mopo-admins".into(),
        };
        assert!(!format!("{oidc:?}").contains("streng-geheim"));
    }
}
