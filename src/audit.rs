//! Audit log: who changed, published or downloaded what, and when.
//!
//! The texts never contain passwords and never the token of a link.

use axum::{
    Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{AppState, db::now, error::ApiError, session::CurrentUser};

/// Writes an entry. `profile` is the ID and name of the profile concerned; the name stays readable
/// even when the profile is deleted later. `text` is user-facing: build it with `i18n::t`/`tf`.
pub async fn record(pool: &SqlitePool, actor: &str, profile: Option<(i64, &str)>, text: &str) {
    let result = sqlx::query(
        "INSERT INTO audit_log (at, actor, profile_id, profile_name, text) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(now())
    .bind(actor)
    .bind(profile.map(|p| p.0))
    .bind(profile.map(|p| p.1))
    .bind(text)
    .execute(pool)
    .await;
    // A failure to write the entry must not undo the action itself, but it must be noticed.
    if let Err(e) = result {
        tracing::error!(error = ?e, "could not write audit entry");
    }
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub id: i64,
    pub at: i64,
    pub actor: String,
    pub profile_id: Option<i64>,
    pub profile_name: Option<String>,
    pub text: String,
}

type EntryRow = (i64, i64, String, Option<i64>, Option<String>, String);

#[derive(Debug, Deserialize)]
pub struct Filter {
    profile_id: Option<i64>,
}

pub async fn list(
    _: CurrentUser,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Entry>>, ApiError> {
    let rows: Vec<EntryRow> = sqlx::query_as(
        "SELECT id, at, actor, profile_id, profile_name, text FROM audit_log
         WHERE (?1 IS NULL OR profile_id = ?1) ORDER BY id DESC LIMIT 300",
    )
    .bind(filter.profile_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, at, actor, profile_id, profile_name, text)| Entry {
                id,
                at,
                actor,
                profile_id,
                profile_name,
                text,
            })
            .collect(),
    ))
}
