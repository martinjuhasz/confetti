//! Sessions: a random token in the cookie, only its hash in the database.

use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, header, request::Parts},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::{
    AppState,
    db::now,
    error::ApiError,
    tokens,
    users::{self, User},
};

pub const SESSION_SECONDS: i64 = 7 * 24 * 3600;

/// 32 random bytes as a URL-safe string.
pub fn random_token() -> String {
    let bytes: [u8; 32] = rand::random();
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn create(pool: &SqlitePool, user_id: i64) -> sqlx::Result<String> {
    let token = random_token();
    let t = now();
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)",
    )
    .bind(hash_token(&token))
    .bind(user_id)
    .bind(t)
    .bind(t + SESSION_SECONDS)
    .execute(pool)
    .await?;
    Ok(token)
}

pub async fn delete(pool: &SqlitePool, token: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
        .bind(hash_token(token))
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_expired(pool: &SqlitePool) -> sqlx::Result<()> {
    let t = now();
    sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(t)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM login_attempts WHERE expires_at <= ?")
        .bind(t)
        .execute(pool)
        .await?;
    Ok(())
}

/// Names and attributes of the two cookies. Over HTTPS with the `__Host-` prefix, which the browser
/// accepts only with `Secure`, `Path=/` and without `Domain`.
#[derive(Clone, Debug)]
pub struct Cookies {
    secure: bool,
}

impl Cookies {
    pub fn new(secure: bool) -> Self {
        Self { secure }
    }

    fn name(&self, base: &str) -> String {
        if self.secure {
            format!("__Host-{base}")
        } else {
            base.to_owned()
        }
    }

    pub fn session_name(&self) -> String {
        self.name("confetti_session")
    }

    pub fn login_name(&self) -> String {
        self.name("confetti_login")
    }

    pub fn set(&self, name: &str, value: &str, max_age: i64) -> String {
        let secure = if self.secure { "; Secure" } else { "" };
        format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")
    }

    pub fn clear(&self, name: &str) -> String {
        self.set(name, "", 0)
    }
}

/// The value of a cookie from the request headers.
pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_owned())
        .filter(|v| !v.is_empty())
}

/// Whoever makes the request: a signed-in user, or the user an API token acts as.
/// Without a valid session or token the request ends with 401.
pub struct CurrentUser(pub User);

/// A user with a browser session. For what a token must not do: managing tokens.
pub struct SessionUser(pub User);

async fn session_user(parts: &Parts, state: &AppState) -> Result<User, ApiError> {
    let token = cookie_value(&parts.headers, &state.cookies.session_name())
        .ok_or(ApiError::Unauthorized)?;
    users::by_session(&state.db, &hash_token(&token))
        .await?
        .ok_or(ApiError::Unauthorized)
}

impl FromRequestParts<AppState> for SessionUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        // A request that presents a token is a token request, even if a cookie came along.
        if tokens::bearer(&parts.headers).is_some() {
            return Err(ApiError::Forbidden);
        }
        Ok(Self(session_user(parts, state).await?))
    }
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        // A wrong token is an error, not a reason to fall back to the cookie.
        if let Some(token) = tokens::bearer(&parts.headers) {
            return tokens::user_by_token(&state.db, token)
                .await?
                .map(Self)
                .ok_or(ApiError::Unauthorized);
        }
        Ok(Self(session_user(parts, state).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn tokens_are_long_and_distinct() {
        let (a, b) = (random_token(), random_token());
        assert_eq!(a.len(), 43);
        assert_ne!(a, b);
        assert_ne!(hash_token(&a), a);
        assert_eq!(hash_token(&a).len(), 64);
    }

    #[test]
    fn cookie_is_found() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; confetti_session=abc; b=2"),
        );
        assert_eq!(
            cookie_value(&headers, "confetti_session").as_deref(),
            Some("abc")
        );
        assert_eq!(cookie_value(&headers, "session"), None);
        assert_eq!(cookie_value(&headers, "c"), None);
    }

    #[test]
    fn cookie_attributes() {
        let https = Cookies::new(true);
        assert_eq!(https.session_name(), "__Host-confetti_session");
        let set = https.set(&https.session_name(), "x", 60);
        assert!(set.contains("HttpOnly") && set.contains("Secure") && set.contains("SameSite=Lax"));
        assert!(
            !Cookies::new(false)
                .set("confetti_session", "x", 60)
                .contains("Secure")
        );
    }
}
