//! Fehler der JSON-Schnittstelle.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::payloads::FieldError;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("nicht angemeldet")]
    Unauthorized,
    #[error("keine Berechtigung")]
    Forbidden,
    #[error("nicht gefunden")]
    NotFound,
    #[error("{0}")]
    BadRequest(String),
    /// Die Anfrage ist verständlich, passt aber nicht zum Zustand (zum Beispiel nichts zu veröffentlichen).
    #[error("{0}")]
    Conflict(String),
    /// Eingaben mit Fehlern je Feld.
    #[error("Bitte die markierten Felder prüfen.")]
    Invalid(Vec<FieldError>),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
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
                // Einzelheiten nur ins Log, nie an den Browser.
                tracing::error!(error = ?e, "interner Fehler");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
        };
        let message = match &self {
            Self::Internal(_) => "interner Fehler".to_owned(),
            other => other.to_string(),
        };
        let mut body = json!({ "error": code, "message": message });
        if let Self::Invalid(fields) = &self {
            body["fields"] = json!(fields);
        }
        (status, Json(body)).into_response()
    }
}
