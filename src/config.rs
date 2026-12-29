//! Settings from environment variables (`MOPO_*`).

use std::{env, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail};
use url::Url;

use crate::crypto::MasterKey;

#[derive(Clone, Debug)]
pub struct Config {
    pub listen: SocketAddr,
    pub data_dir: PathBuf,
    /// Address at which browsers and devices reach the service, without a trailing slash.
    pub public_url: Url,
    pub oidc: OidcConfig,
    /// Key for the stored passwords; from the environment only, never in the database.
    pub master_key: MasterKey,
}

#[derive(Clone)]
pub struct OidcConfig {
    pub issuer: String,
    pub client_id: String,
    /// Empty for public clients that rely on PKCE alone.
    pub client_secret: Option<String>,
    pub scopes: Vec<String>,
    /// Name of the claim that holds the groups of the user.
    pub groups_claim: String,
    /// Only members of this group may sign in.
    pub admin_group: String,
}

// Hand-written Debug so that the client secret never ends up in a log.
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
    var(name).with_context(|| format!("environment variable {name} is missing"))
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let listen = var("MOPO_LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into());
        let listen = listen
            .parse()
            .with_context(|| format!("MOPO_LISTEN is not an address: {listen}"))?;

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

    /// Origin (`scheme://host[:port]`) that the Origin header is checked against.
    pub fn public_origin(&self) -> String {
        self.public_url.origin().ascii_serialization()
    }

    pub fn redirect_url(&self) -> String {
        format!("{}/auth/callback", self.public_origin())
    }
}

pub fn parse_public_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).with_context(|| format!("MOPO_PUBLIC_URL is not a URL: {raw}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("MOPO_PUBLIC_URL must start with http:// or https://: {raw}");
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        bail!("MOPO_PUBLIC_URL must not contain a path: {raw}");
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_url_without_path() {
        assert!(parse_public_url("https://mopo.example.org").is_ok());
        assert!(parse_public_url("http://localhost:8080/").is_ok());
        assert!(parse_public_url("https://mopo.example.org/app").is_err());
        assert!(parse_public_url("ftp://mopo.example.org").is_err());
        assert!(parse_public_url("mopo.example.org").is_err());
    }

    #[test]
    fn debug_hides_the_secret() {
        let oidc = OidcConfig {
            issuer: "https://id.example.org".into(),
            client_id: "mopo".into(),
            client_secret: Some("top-secret".into()),
            scopes: vec![],
            groups_claim: "groups".into(),
            admin_group: "mopo-admins".into(),
        };
        assert!(!format!("{oidc:?}").contains("top-secret"));
    }
}
