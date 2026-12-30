//! API tokens: access for scripts and agents without a browser session.
//!
//! A token is sent as `Authorization: Bearer confetti_…` and may do everything its creator may, except
//! manage tokens: that needs a session, so that a leaked token cannot mint successors.
//! Only the hash is stored; the token itself is shown once, when it is created.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    AppState, audit,
    db::now,
    error::ApiError,
    i18n::{t, tf},
    payloads::FieldError,
    session::{SessionUser, hash_token, random_token},
    users::User,
};

const PREFIX: &str = "confetti_";
const MAX_TOKENS: i64 = 50;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list, create))
        .routes(routes!(revoke))
}

/// The token of a request, if it carries one.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then_some(token.trim())
}

/// The user a token acts as. The name says that it was a token, for the audit trail.
pub async fn user_by_token(pool: &SqlitePool, token: &str) -> sqlx::Result<Option<User>> {
    if !token.starts_with(PREFIX) {
        return Ok(None);
    }
    type Row = (i64, String, i64, Option<String>, i64, Option<i64>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT k.id, k.name, u.id, u.email, u.last_login_at, k.last_used_at
         FROM api_tokens k JOIN users u ON u.id = k.user_id WHERE k.token_hash = ?",
    )
    .bind(hash_token(token))
    .fetch_optional(pool)
    .await?;
    let Some((token_id, name, user_id, email, last_login_at, last_used_at)) = row else {
        return Ok(None);
    };
    // Once a minute is precise enough and spares a write per request.
    let at = now();
    if last_used_at.is_none_or(|used| at - used >= 60) {
        sqlx::query("UPDATE api_tokens SET last_used_at = ? WHERE id = ?")
            .bind(at)
            .bind(token_id)
            .execute(pool)
            .await?;
    }
    Ok(Some(User {
        id: user_id,
        name: tf("API token “{name}”", &[("name", &name)]),
        email,
        last_login_at,
    }))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct Token {
    id: i64,
    name: String,
    created_by: String,
    created_at: i64,
    last_used_at: Option<i64>,
}

async fn all(pool: &SqlitePool) -> sqlx::Result<Vec<Token>> {
    let rows: Vec<(i64, String, String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT k.id, k.name, u.name, k.created_at, k.last_used_at
         FROM api_tokens k JOIN users u ON u.id = k.user_id ORDER BY k.id DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, created_by, created_at, last_used_at)| Token {
            id,
            name,
            created_by,
            created_at,
            last_used_at,
        })
        .collect())
}

/// The API tokens. Managing tokens needs a browser session: a token cannot list, create or revoke tokens.
#[utoipa::path(get, path = "/tokens", tag = "Tokens", responses(
    (status = 200, description = "The tokens, without their values", body = [Token]),
    (status = 403, description = "Requested with a token", body = crate::error::ErrorBody)
))]
async fn list(_: SessionUser, State(state): State<AppState>) -> Result<Json<Vec<Token>>, ApiError> {
    Ok(Json(all(&state.db).await?))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct TokenInput {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct CreatedToken {
    /// The token itself. It cannot be shown again.
    token: String,
    tokens: Vec<Token>,
}

/// Creates an API token. Needs a browser session.
#[utoipa::path(post, path = "/tokens", tag = "Tokens", request_body = TokenInput, responses(
    (status = 201, description = "The token, shown this once", body = CreatedToken),
    (status = 403, description = "Requested with a token", body = crate::error::ErrorBody)
))]
async fn create(
    SessionUser(user): SessionUser,
    State(state): State<AppState>,
    Json(input): Json<TokenInput>,
) -> Result<(StatusCode, Json<CreatedToken>), ApiError> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err(ApiError::Invalid(vec![FieldError {
            field: "name".into(),
            message: t("Please say what the token is for (at most 60 characters).").to_owned(),
        }]));
    }
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM api_tokens")
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_TOKENS {
        return Err(ApiError::Conflict(
            t("There are already 50 tokens. Revoke one first.").to_owned(),
        ));
    }
    let token = format!("{PREFIX}{}", random_token());
    sqlx::query(
        "INSERT INTO api_tokens (user_id, name, token_hash, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(user.id)
    .bind(name)
    .bind(hash_token(&token))
    .bind(now())
    .execute(&state.db)
    .await?;
    audit::record(
        &user.name,
        None,
        &tf("API token “{name}” created", &[("name", &name)]),
    );
    Ok((
        StatusCode::CREATED,
        Json(CreatedToken {
            token,
            tokens: all(&state.db).await?,
        }),
    ))
}

/// Revokes an API token at once. Needs a browser session.
#[utoipa::path(delete, path = "/tokens/{id}", tag = "Tokens", params(("id" = i64, Path, description = "Token")), responses(
    (status = 200, description = "The remaining tokens", body = [Token]),
    (status = 403, description = "Requested with a token", body = crate::error::ErrorBody)
))]
async fn revoke(
    SessionUser(user): SessionUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Token>>, ApiError> {
    let name: Option<(String,)> =
        sqlx::query_as("DELETE FROM api_tokens WHERE id = ? RETURNING name")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (name,) = name.ok_or(ApiError::NotFound)?;
    audit::record(
        &user.name,
        None,
        &tf("API token “{name}” revoked", &[("name", &name)]),
    );
    Ok(Json(all(&state.db).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn bearer_token_from_the_header() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer(&headers), None);
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(bearer(&headers), None);
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("bearer confetti_abc"),
        );
        assert_eq!(bearer(&headers), Some("confetti_abc"));
    }
}
