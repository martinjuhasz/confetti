//! Errors of the JSON API.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{i18n::t, payloads::FieldError};

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("Not signed in.")]
    Unauthorized,
    #[error("Not allowed.")]
    Forbidden,
    #[error("Not found.")]
    NotFound,
    #[error("{0}")]
    BadRequest(String),
    /// The request is understood but does not fit the current state (nothing to publish, for example).
    /// The text is already in the language of the instance.
    #[error("{0}")]
    Conflict(String),
    /// Input with errors per field.
    #[error("Please check the marked fields.")]
    Invalid(Vec<FieldError>),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

/// What every error answers with.
#[derive(utoipa::ToSchema)]
#[schema(as = Error)]
#[allow(dead_code)]
pub struct ErrorBody {
    /// Stable word for the kind of error: `unauthorized`, `forbidden`, `not_found`, `bad_request`, `conflict`,
    /// `invalid` or `internal`.
    error: String,
    /// For a person, in the language of the instance.
    message: String,
    /// With `invalid`: one entry per problem. `field` is stable, `message` is for a person.
    fields: Option<Vec<FieldError>>,
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        Self::Internal(e.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            Self::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            Self::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
            Self::Internal(e) => {
                // Details go to the log only, never to the browser.
                tracing::error!(error = ?e, "internal error");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
        };
        let message = match &self {
            Self::Internal(_) => t("Internal error.").to_owned(),
            Self::Unauthorized => t("Not signed in.").to_owned(),
            Self::Forbidden => t("Not allowed.").to_owned(),
            Self::NotFound => t("Not found.").to_owned(),
            Self::Invalid(_) => t("Please check the marked fields.").to_owned(),
            Self::BadRequest(text) | Self::Conflict(text) => text.clone(),
        };
        let mut body = json!({ "error": code, "message": message });
        if let Self::Invalid(fields) = &self {
            body["fields"] = json!(fields);
        }
        (status, Json(body)).into_response()
    }
}
