//! Sign-in with OpenID Connect (authorization code with PKCE).

use anyhow::{Context, Result, anyhow, bail};
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet, EndpointNotSet,
    EndpointSet, IssuerUrl, Nonce, OAuth2TokenResponse, PkceCodeChallenge, PkceCodeVerifier,
    RedirectUrl, Scope, TokenResponse,
    core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
    reqwest,
};
use serde::Deserialize;
use tokio::sync::OnceCell;

use crate::{
    AppState,
    config::OidcConfig,
    db::now,
    session::{self, cookie_value, hash_token},
    users,
};

const LOGIN_SECONDS: i64 = 600;

type Client = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

pub struct Oidc {
    config: OidcConfig,
    redirect_url: String,
    http: reqwest::Client,
    // Loaded on the first sign-in, so the service starts even while the provider is down.
    metadata: OnceCell<CoreProviderMetadata>,
}

/// What is known about the person after a successful sign-in.
#[derive(Debug, PartialEq)]
pub struct Identity {
    pub subject: String,
    pub name: String,
    pub email: Option<String>,
    pub groups: Vec<String>,
}

impl Oidc {
    pub fn new(config: OidcConfig, redirect_url: String) -> Result<Self> {
        // Follow no redirects: protects against SSRF through the provider.
        let http = reqwest::ClientBuilder::new()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(15))
            .build()?;
        Ok(Self {
            config,
            redirect_url,
            http,
            metadata: OnceCell::new(),
        })
    }

    async fn client(&self) -> Result<Client> {
        let metadata = self
            .metadata
            .get_or_try_init(|| async {
                let issuer = IssuerUrl::new(self.config.issuer.clone())?;
                CoreProviderMetadata::discover_async(issuer, &self.http)
                    .await
                    .map_err(|e| anyhow!("cannot read OIDC provider {}: {e}", self.config.issuer))
            })
            .await?;
        Ok(CoreClient::from_provider_metadata(
            metadata.clone(),
            ClientId::new(self.config.client_id.clone()),
            self.config.client_secret.clone().map(ClientSecret::new),
        )
        .set_redirect_uri(RedirectUrl::new(self.redirect_url.clone())?))
    }

    /// The URL at the provider, plus the values that are kept until the browser comes back.
    async fn start(&self) -> Result<(String, String, String, String)> {
        let client = self.client().await?;
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let mut request = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .set_pkce_challenge(challenge);
        // The library adds "openid" itself.
        for scope in self.config.scopes.iter().filter(|s| *s != "openid") {
            request = request.add_scope(Scope::new(scope.clone()));
        }
        let (url, state, nonce) = request.url();
        Ok((
            url.to_string(),
            state.secret().clone(),
            nonce.secret().clone(),
            verifier.secret().clone(),
        ))
    }

    /// Exchanges the code for an ID token, verifies it and reads the claims about the person.
    async fn finish(&self, code: String, nonce: String, verifier: String) -> Result<Identity> {
        let client = self.client().await?;
        let tokens = client
            .exchange_code(AuthorizationCode::new(code))?
            .set_pkce_verifier(PkceCodeVerifier::new(verifier))
            .request_async(&self.http)
            .await
            .map_err(|e| anyhow!("code exchange failed: {e}"))?;
        let _ = tokens.access_token();
        let id_token = tokens.id_token().context("response without an ID token")?;
        // Verifies signature, issuer, audience, expiry and nonce.
        let claims = id_token
            .claims(&client.id_token_verifier(), &Nonce::new(nonce))
            .map_err(|e| anyhow!("invalid ID token: {e}"))?;
        let subject = claims.subject().to_string();
        // The remaining claims come from the same token that was just verified.
        let payload = jwt_payload(&id_token.to_string())?;
        Ok(identity_from_claims(
            subject,
            &payload,
            &self.config.groups_claim,
        ))
    }
}

fn jwt_payload(jwt: &str) -> Result<serde_json::Value> {
    let part = jwt
        .split('.')
        .nth(1)
        .context("ID token has no payload part")?;
    let bytes = URL_SAFE_NO_PAD
        .decode(part.trim_end_matches('='))
        .context("cannot decode ID token")?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn identity_from_claims(
    subject: String,
    claims: &serde_json::Value,
    groups_claim: &str,
) -> Identity {
    let text = |key: &str| {
        claims
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let email = text("email");
    let name = text("name")
        .or_else(|| text("preferred_username"))
        .or_else(|| email.clone())
        .unwrap_or_else(|| subject.clone());
    // Depending on the provider, groups arrive as a list or as a single string.
    let groups = match claims.get(groups_claim) {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str())
            .map(str::to_owned)
            .collect(),
        Some(serde_json::Value::String(s)) => vec![s.clone()],
        _ => vec![],
    };
    Identity {
        subject,
        name,
        email,
        groups,
    }
}

/// Only paths of this site, so that the sign-in never redirects to a foreign site.
pub fn safe_return_to(raw: Option<&str>) -> &str {
    match raw {
        Some(p)
            if p.starts_with('/')
                && !p.starts_with("//")
                && !p.contains('\\')
                && !p.contains(['\r', '\n']) =>
        {
            p
        }
        _ => "/",
    }
}

#[derive(Deserialize)]
pub struct LoginQuery {
    return_to: Option<String>,
}

/// `GET /auth/login`: redirects to the OIDC provider.
pub async fn login(State(state): State<AppState>, Query(q): Query<LoginQuery>) -> Response {
    match start_login(&state, safe_return_to(q.return_to.as_deref())).await {
        Ok(response) => response,
        Err(e) => {
            tracing::error!(error = ?e, "could not start sign-in");
            Redirect::to("/?error=provider").into_response()
        }
    }
}

async fn start_login(state: &AppState, return_to: &str) -> Result<Response> {
    session::delete_expired(&state.db).await?;
    let (url, csrf_state, nonce, verifier) = state.oidc.start().await?;
    sqlx::query(
        "INSERT INTO login_attempts (state_hash, nonce, pkce_verifier, return_to, expires_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(hash_token(&csrf_state))
    .bind(nonce)
    .bind(verifier)
    .bind(return_to)
    .bind(now() + LOGIN_SECONDS)
    .execute(&state.db)
    .await?;
    // The cookie ties the sign-in to this browser.
    let cookie = state
        .cookies
        .set(&state.cookies.login_name(), &csrf_state, LOGIN_SECONDS);
    Ok((
        StatusCode::SEE_OTHER,
        [(header::LOCATION, url), (header::SET_COOKIE, cookie)],
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// `GET /auth/callback`: the browser comes back from the OIDC provider.
pub async fn callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let clear_login = state.cookies.clear(&state.cookies.login_name());
    match finish_login(&state, &headers, q).await {
        Ok((session_token, return_to)) => {
            let session_cookie = state.cookies.set(
                &state.cookies.session_name(),
                &session_token,
                session::SESSION_SECONDS,
            );
            let mut response = Redirect::to(&return_to).into_response();
            let h = response.headers_mut();
            h.append(
                header::SET_COOKIE,
                session_cookie.parse().expect("cookie is a valid header"),
            );
            h.append(
                header::SET_COOKIE,
                clear_login.parse().expect("cookie is a valid header"),
            );
            response
        }
        Err(e) => {
            tracing::warn!(error = ?e, "sign-in rejected");
            let reason = match e.is::<NotPermitted>() {
                true => "access",
                false => "login",
            };
            (
                StatusCode::SEE_OTHER,
                [
                    (header::LOCATION, format!("/?error={reason}")),
                    (header::SET_COOKIE, clear_login),
                ],
            )
                .into_response()
        }
    }
}

/// The sign-in at the provider succeeded, but the account is not in the permitted group.
#[derive(Debug)]
struct NotPermitted;

impl std::fmt::Display for NotPermitted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("account is not in the permitted group")
    }
}

impl std::error::Error for NotPermitted {}

async fn finish_login(
    state: &AppState,
    headers: &HeaderMap,
    q: CallbackQuery,
) -> Result<(String, String)> {
    if let Some(error) = q.error {
        bail!("provider reports: {error}");
    }
    let code = q.code.context("parameter code is missing")?;
    let csrf_state = q.state.context("parameter state is missing")?;
    let cookie =
        cookie_value(headers, &state.cookies.login_name()).context("sign-in cookie is missing")?;
    if cookie != csrf_state {
        bail!("state does not match the sign-in cookie");
    }
    // Every sign-in attempt is valid exactly once.
    let attempt: Option<(String, String, String, i64)> = sqlx::query_as(
        "DELETE FROM login_attempts WHERE state_hash = ? RETURNING nonce, pkce_verifier, return_to, expires_at",
    )
    .bind(hash_token(&csrf_state))
    .fetch_optional(&state.db)
    .await?;
    let (nonce, verifier, return_to, expires_at) =
        attempt.context("unknown or already used sign-in attempt")?;
    if expires_at <= now() {
        bail!("sign-in attempt expired");
    }

    let identity = state.oidc.finish(code, nonce, verifier).await?;
    // Whoever is not in the permitted group gets neither a user nor a session.
    if !users::may_sign_in(&identity.groups, state.config.oidc.group.as_deref()) {
        return Err(NotPermitted.into());
    }
    let user = users::upsert_on_login(
        &state.db,
        &identity.subject,
        &identity.name,
        identity.email.as_deref(),
    )
    .await?;
    tracing::info!(user_id = user.id, "signed in");
    let token = session::create(&state.db, user.id).await?;
    Ok((token, return_to))
}

/// `POST /auth/logout`: ends the session.
pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let name = state.cookies.session_name();
    if let Some(token) = cookie_value(&headers, &name)
        && let Err(e) = session::delete(&state.db, &token).await
    {
        tracing::error!(error = ?e, "could not delete session");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    (
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, state.cookies.clear(&name))],
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn return_only_to_own_paths() {
        assert_eq!(safe_return_to(Some("/profile/3")), "/profile/3");
        assert_eq!(safe_return_to(Some("https://evil.example")), "/");
        assert_eq!(safe_return_to(Some("//evil.example")), "/");
        assert_eq!(safe_return_to(Some("/\\evil.example")), "/");
        assert_eq!(safe_return_to(Some("profile")), "/");
        assert_eq!(safe_return_to(None), "/");
    }

    #[test]
    fn identity_from_full_claims() {
        let claims = json!({"name": "Test Person", "email": "test@example.org", "groups": ["a", "confetti-admins"]});
        let id = identity_from_claims("sub-1".into(), &claims, "groups");
        assert_eq!(id.name, "Test Person");
        assert_eq!(id.email.as_deref(), Some("test@example.org"));
        assert_eq!(id.groups, vec!["a", "confetti-admins"]);
    }

    #[test]
    fn identity_from_sparse_claims() {
        let id = identity_from_claims(
            "sub-1".into(),
            &json!({"preferred_username": "tp"}),
            "groups",
        );
        assert_eq!(
            (id.name.as_str(), id.email, id.groups.len()),
            ("tp", None, 0)
        );
        let id = identity_from_claims(
            "sub-1".into(),
            &json!({"roles": "confetti-admins"}),
            "roles",
        );
        assert_eq!(
            (id.name.as_str(), id.groups),
            ("sub-1", vec!["confetti-admins".to_owned()])
        );
    }

    #[test]
    fn payload_from_jwt() {
        let body = URL_SAFE_NO_PAD.encode(br#"{"sub":"x","groups":["g"]}"#);
        let payload = jwt_payload(&format!("header.{body}.signature")).unwrap();
        assert_eq!(payload["groups"][0], "g");
        assert!(jwt_payload("broken").is_err());
    }
}
