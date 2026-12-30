//! Comparison of two states of a profile: what changed between two versions, or in the draft since
//! the latest version. Passwords never appear, only the fact that they changed.

use std::collections::HashMap;

use anyhow::Context;
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    AppState,
    error::ApiError,
    i18n::{self, t, tf},
    payloads::{self, Field, Input, Kind},
    profiles,
    render::{PayloadData, Snapshot},
    session::CurrentUser,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(compare))
}

#[derive(Debug, Serialize, PartialEq, utoipa::ToSchema)]
pub struct Line {
    pub label: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, utoipa::ToSchema)]
pub struct Change {
    pub title: String,
    /// `added`, `removed` or `changed`.
    pub change: &'static str,
    pub lines: Vec<Line>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct Comparison {
    /// Older side; `null` when there is none and everything counts as new.
    from: Option<i64>,
    /// Newer side; `null` stands for the draft.
    to: Option<i64>,
    changes: Vec<Change>,
}

fn title(payload: &PayloadData) -> String {
    payloads::kind(&payload.kind)
        .map(|k| k.title(&payload.fields))
        .unwrap_or_else(|| payload.kind.clone())
}

/// A field value the way a person reads it.
fn display(field: &Field, value: Option<&Value>, snapshot: &Snapshot) -> Option<String> {
    let value = value?;
    Some(match (&field.input, value) {
        (_, Value::Bool(true)) => t("Yes").into(),
        (_, Value::Bool(false)) => t("No").into(),
        (Input::Select { options }, Value::String(s)) => options
            .iter()
            .find(|(v, _)| v == s)
            .map(|(_, label)| t(label).to_owned())
            .unwrap_or_else(|| s.clone()),
        (Input::Ref { .. }, Value::String(uuid)) => snapshot
            .payloads
            .iter()
            .find(|p| &p.uuid == uuid)
            .map(title)
            .unwrap_or_else(|| t("(missing)").into()),
        (Input::File { .. }, Value::Object(file)) => file
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_else(|| t("File"))
            .to_owned(),
        (_, Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        (_, Value::String(s)) => s.clone(),
        (_, other) => other.to_string(),
    })
}

fn payload_lines(
    kind: &Kind,
    old: Option<(&PayloadData, &Snapshot)>,
    new: Option<(&PayloadData, &Snapshot)>,
) -> Vec<Line> {
    let mut lines = Vec::new();
    for field in &kind.fields {
        let secret = matches!(
            field.input,
            Input::Secret { .. } | Input::File { secret: true, .. }
        );
        if secret {
            let state = |side: Option<(&PayloadData, &Snapshot)>| {
                side.map(|(p, _)| {
                    (
                        p.secrets.iter().any(|s| s == field.key),
                        p.marks.get(field.key).cloned(),
                    )
                })
                .unwrap_or((false, None))
            };
            let (had, old_mark) = state(old);
            let (has, new_mark) = state(new);
            let word = |present: bool| present.then(|| t("stored").to_owned());
            if had != has {
                lines.push(Line {
                    label: t(field.label).into(),
                    before: word(had),
                    after: word(has),
                });
            } else if had && old_mark.is_some() && new_mark.is_some() && old_mark != new_mark {
                lines.push(Line {
                    label: t(field.label).into(),
                    before: Some(t("stored").into()),
                    after: Some(t("changed").into()),
                });
            }
            continue;
        }
        let raw = |side: Option<(&PayloadData, &Snapshot)>| {
            side.and_then(|(p, _)| p.fields.get(field.key).cloned())
        };
        if raw(old) == raw(new) {
            continue;
        }
        let shown = |side: Option<(&PayloadData, &Snapshot)>| {
            side.and_then(|(p, s)| display(field, p.fields.get(field.key), s))
        };
        let (before, mut after) = (shown(old), shown(new));
        // Same file name, different content.
        if before == after && before.is_some() {
            after = after.map(|a| tf("{name} (new content)", &[("name", &a)]));
        }
        if before != after {
            lines.push(Line {
                label: t(field.label).into(),
                before,
                after,
            });
        }
    }
    // The type of a raw payload is not part of the form.
    if kind.id == "raw" {
        let payload_type = |side: Option<(&PayloadData, &Snapshot)>| {
            side.and_then(|(p, _)| p.fields.get("payload_type"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        if payload_type(old) != payload_type(new) {
            lines.push(Line {
                label: "PayloadType".into(),
                before: payload_type(old),
                after: payload_type(new),
            });
        }
    }
    lines
}

/// Differences from `old` to `new`, in the order of `new`; removed payloads at the end.
pub fn diff(old: &Snapshot, new: &Snapshot) -> Vec<Change> {
    let mut changes = Vec::new();

    let day = |d: &Option<String>| {
        d.as_deref()
            .and_then(crate::render::day_to_unix)
            .map(i18n::date)
    };
    let text = |s: &str| (!s.is_empty()).then(|| s.to_owned());
    let general = [
        (t("Name"), text(&old.name), text(&new.name)),
        (
            t("Description"),
            text(&old.description),
            text(&new.description),
        ),
        (
            t("Organization"),
            text(&old.organization),
            text(&new.organization),
        ),
        (
            t("Notice before installation"),
            text(&old.consent_text),
            text(&new.consent_text),
        ),
        (
            t("Remove automatically on"),
            day(&old.removal_date),
            day(&new.removal_date),
        ),
    ];
    let lines: Vec<Line> = general
        .into_iter()
        .filter(|(_, before, after)| before != after)
        .map(|(label, before, after)| Line {
            label: label.into(),
            before,
            after,
        })
        .collect();
    if !lines.is_empty() {
        changes.push(Change {
            title: t("General").into(),
            change: "changed",
            lines,
        });
    }

    let before: HashMap<&str, &PayloadData> =
        old.payloads.iter().map(|p| (p.uuid.as_str(), p)).collect();
    for payload in &new.payloads {
        let Some(kind) = payloads::kind(&payload.kind) else {
            continue;
        };
        match before.get(payload.uuid.as_str()) {
            None => changes.push(Change {
                title: title(payload),
                change: "added",
                lines: payload_lines(kind, None, Some((payload, new))),
            }),
            Some(previous) => {
                let lines = payload_lines(kind, Some((previous, old)), Some((payload, new)));
                if !lines.is_empty() {
                    changes.push(Change {
                        title: title(payload),
                        change: "changed",
                        lines,
                    });
                }
            }
        }
    }
    for payload in &old.payloads {
        if !new.payloads.iter().any(|p| p.uuid == payload.uuid) {
            changes.push(Change {
                title: title(payload),
                change: "removed",
                lines: Vec::new(),
            });
        }
    }
    changes
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct CompareQuery {
    /// Older side; if omitted, the version before `to`, or the latest one for the draft.
    from: Option<i64>,
    /// Newer side; if omitted, the draft.
    to: Option<i64>,
}

/// What changed between two states of a profile.
///
/// Without `to` the newer side is the draft; without `from` the older side is the version before. Passwords
/// never appear, only the fact that they changed.
#[utoipa::path(get, path = "/profiles/{id}/diff", tag = "Versions", params(("id" = i64, Path, description = "Profile"), CompareQuery), responses(
    (status = 200, description = "The changes, payload by payload", body = Comparison)
))]
async fn compare(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<CompareQuery>,
) -> Result<Json<Comparison>, ApiError> {
    let mut conn = state.db.acquire().await?;
    let version =
        async |conn: &mut sqlx::SqliteConnection, number: i64| -> Result<Snapshot, ApiError> {
            let row: Option<(String,)> = sqlx::query_as(
                "SELECT snapshot FROM profile_versions WHERE profile_id = ? AND number = ?",
            )
            .bind(id)
            .bind(number)
            .fetch_optional(&mut *conn)
            .await?;
            let (json,) = row.ok_or(ApiError::NotFound)?;
            Ok(serde_json::from_str(&json).context("reading the stored snapshot")?)
        };

    let new = match query.to {
        Some(number) => version(&mut conn, number).await?,
        None => {
            let (mut draft, _) = profiles::load_draft(&mut conn, id).await?;
            let secrets = profiles::load_secrets(&mut conn, &state.config.master_key, id).await?;
            profiles::mark_secrets(&mut draft, &secrets, &state.config.master_key);
            draft
        }
    };
    let from = match (query.from, query.to) {
        (Some(from), _) => Some(from),
        (None, Some(to)) => (to > 1).then_some(to - 1),
        (None, None) => {
            let (latest,): (Option<i64>,) =
                sqlx::query_as("SELECT MAX(number) FROM profile_versions WHERE profile_id = ?")
                    .bind(id)
                    .fetch_one(&mut *conn)
                    .await?;
            latest
        }
    };
    let changes = match from {
        Some(number) => diff(&version(&mut conn, number).await?, &new),
        // Without an older side everything is new.
        None => diff(
            &Snapshot {
                payloads: Vec::new(),
                ..new.clone()
            },
            &new,
        ),
    };
    Ok(Json(Comparison {
        from,
        to: query.to,
        changes,
    }))
}
