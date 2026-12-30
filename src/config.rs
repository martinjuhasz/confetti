//! Settings from environment variables (`CONFETTI_*`).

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
    /// If set, only members of this group may sign in. Otherwise every account of the provider may.
    pub group: Option<String>,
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
            .field("group", &self.group)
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
        let listen = var("CONFETTI_LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into());
        let listen = listen
            .parse()
            .with_context(|| format!("CONFETTI_LISTEN is not an address: {listen}"))?;

        let public_url = parse_public_url(&required("CONFETTI_PUBLIC_URL")?)?;

        // The old name restricted sign-in. Ignoring it silently would open the instance to every account.
        if var("CONFETTI_OIDC_ADMIN_GROUP").is_some() {
            bail!(
                "CONFETTI_OIDC_ADMIN_GROUP is now called CONFETTI_OIDC_GROUP; rename the variable"
            );
        }

        Ok(Self {
            listen,
            data_dir: var("CONFETTI_DATA_DIR")
                .unwrap_or_else(|| "./data".into())
                .into(),
            public_url,
            master_key: MasterKey::from_base64(&required("CONFETTI_MASTER_KEY")?)?,
            oidc: OidcConfig {
                issuer: required("CONFETTI_OIDC_ISSUER")?,
                client_id: required("CONFETTI_OIDC_CLIENT_ID")?,
                client_secret: var("CONFETTI_OIDC_CLIENT_SECRET"),
                scopes: var("CONFETTI_OIDC_SCOPES")
                    .unwrap_or_else(|| "openid profile email groups".into())
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect(),
                groups_claim: var("CONFETTI_OIDC_GROUPS_CLAIM").unwrap_or_else(|| "groups".into()),
                group: var("CONFETTI_OIDC_GROUP"),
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
    let url =
        Url::parse(raw).with_context(|| format!("CONFETTI_PUBLIC_URL is not a URL: {raw}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("CONFETTI_PUBLIC_URL must start with http:// or https://: {raw}");
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        bail!("CONFETTI_PUBLIC_URL must not contain a path: {raw}");
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_url_without_path() {
        assert!(parse_public_url("https://confetti.example.org").is_ok());
        assert!(parse_public_url("http://localhost:8080/").is_ok());
        assert!(parse_public_url("https://confetti.example.org/app").is_err());
        assert!(parse_public_url("ftp://confetti.example.org").is_err());
        assert!(parse_public_url("confetti.example.org").is_err());
    }

    #[test]
    fn debug_hides_the_secret() {
        let oidc = OidcConfig {
            issuer: "https://id.example.org".into(),
            client_id: "confetti".into(),
            client_secret: Some("top-secret".into()),
            scopes: vec![],
            groups_claim: "groups".into(),
            group: Some("confetti-admins".into()),
        };
        assert!(!format!("{oidc:?}").contains("top-secret"));
    }
}
