//! Variants: the placeholders of a profile and the sets of values filled in for them.
//! A variant is, for example, a person, a device or a mailbox.
//!
//! The values do not belong to a version. They are filled into the finished file on every delivery
//! and therefore take effect immediately, without publishing the profile again.

use std::collections::{HashMap, HashSet};

use anyhow::Context;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    AppState, audit,
    error::ApiError,
    i18n::{t, tf},
    payloads::{FieldError, valid_variable},
    profiles::{self, ProfileDetail},
    session::CurrentUser,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(set_variables))
        .routes(routes!(create))
        .routes(routes!(update, remove))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, utoipa::ToSchema)]
pub struct Variable {
    /// Name of the placeholder, written `{{key}}` in the profile.
    pub key: String,
    pub label: String,
    /// The value is stored encrypted and never returned again.
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct VariantOut {
    pub id: i64,
    pub name: String,
    #[schema(value_type = Object)]
    pub values: Map<String, Value>,
    /// Names of the stored secret values.
    pub secrets: Vec<String>,
    /// There is a value for every placeholder.
    pub complete: bool,
}

fn secret_context(variant_id: i64, key: &str) -> String {
    format!("variant:{variant_id}:{key}")
}

pub(crate) async fn variables(
    conn: &mut SqliteConnection,
    profile_id: i64,
) -> Result<Vec<Variable>, ApiError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT variables FROM profiles WHERE id = ?")
        .bind(profile_id)
        .fetch_optional(&mut *conn)
        .await?;
    let (json,) = row.ok_or(ApiError::NotFound)?;
    Ok(serde_json::from_str(&json).context("reading the stored placeholders")?)
}

pub(crate) async fn list(
    conn: &mut SqliteConnection,
    profile_id: i64,
    variables: &[Variable],
) -> Result<Vec<VariantOut>, ApiError> {
    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, name, vals FROM variants WHERE profile_id = ? ORDER BY name COLLATE NOCASE, id",
    )
    .bind(profile_id)
    .fetch_all(&mut *conn)
    .await?;
    let secret_rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT s.variant_id, s.key FROM variant_secrets s JOIN variants v ON v.id = s.variant_id
         WHERE v.profile_id = ? ORDER BY s.key",
    )
    .bind(profile_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut secrets: HashMap<i64, Vec<String>> = HashMap::new();
    for (id, key) in secret_rows {
        secrets.entry(id).or_default().push(key);
    }
    let mut out = Vec::new();
    for (id, name, vals) in rows {
        let values: Map<String, Value> =
            serde_json::from_str(&vals).context("reading the stored values")?;
        let secrets = secrets.remove(&id).unwrap_or_default();
        let complete = variables.iter().all(|v| match v.secret {
            true => secrets.contains(&v.key),
            false => values.contains_key(&v.key),
        });
        out.push(VariantOut {
            id,
            name,
            values,
            secrets,
            complete,
        });
    }
    Ok(out)
}

/// Name and decrypted values of a variant, ready to be filled in.
/// A missing value is a conflict whose message names the variant and the placeholder.
pub(crate) async fn values(
    state: &AppState,
    profile_id: i64,
    variant_id: i64,
) -> Result<(String, HashMap<String, String>), ApiError> {
    let mut conn = state.db.acquire().await?;
    let variables = variables(&mut conn, profile_id).await?;
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT name, vals FROM variants WHERE id = ? AND profile_id = ?")
            .bind(variant_id)
            .bind(profile_id)
            .fetch_optional(&mut *conn)
            .await?;
    let (name, vals) = row.ok_or(ApiError::NotFound)?;
    let plain: Map<String, Value> =
        serde_json::from_str(&vals).context("reading the stored values")?;
    let sealed: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT key, sealed FROM variant_secrets WHERE variant_id = ?")
            .bind(variant_id)
            .fetch_all(&mut *conn)
            .await?;
    let mut sealed: HashMap<String, Vec<u8>> = sealed.into_iter().collect();

    let mut out = HashMap::new();
    for variable in &variables {
        let value = if variable.secret {
            match sealed.remove(&variable.key) {
                Some(bytes) => {
                    let opened = state
                        .config
                        .master_key
                        .open(&secret_context(variant_id, &variable.key), &bytes)?;
                    Some(String::from_utf8(opened).context("secret value is not UTF-8")?)
                }
                None => None,
            }
        } else {
            plain
                .get(&variable.key)
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        match value {
            Some(value) => {
                out.insert(variable.key.clone(), value);
            }
            None => {
                return Err(ApiError::Conflict(tf(
                    "“{name}” still lacks the value for “{label}”.",
                    &[("name", &name), ("label", &variable.label)],
                )));
            }
        }
    }
    Ok((name, out))
}

fn problem(field: impl Into<String>, message: impl Into<String>) -> ApiError {
    ApiError::Invalid(vec![FieldError {
        field: field.into(),
        message: message.into(),
    }])
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct VariablesInput {
    variables: Vec<Variable>,
}

/// Defines the placeholders of the profile. Values of removed placeholders are deleted.
///
/// The list replaces the existing one, so send every placeholder that is to stay.
#[utoipa::path(put, path = "/profiles/{id}/variables", tag = "Placeholders and variants", params(("id" = i64, Path, description = "Profile")), request_body = VariablesInput, responses(
    (status = 200, description = "The whole profile after the change", body = ProfileDetail)
))]
async fn set_variables(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<VariablesInput>,
) -> Result<Json<ProfileDetail>, ApiError> {
    if input.variables.len() > 20 {
        return Err(problem("variables", t("At most 20 placeholders.")));
    }
    let mut seen = HashSet::new();
    let mut clean = Vec::new();
    for (i, v) in input.variables.into_iter().enumerate() {
        let key = v.key.trim().to_owned();
        let label = v.label.trim().to_owned();
        if !valid_variable(&key) {
            return Err(problem(
                format!("variables.{i}.key"),
                t("Only lowercase letters, digits and underscores, at most 30 characters."),
            ));
        }
        if !seen.insert(key.clone()) {
            return Err(problem(format!("variables.{i}.key"), t("Already exists.")));
        }
        if label.is_empty() || label.chars().count() > 60 {
            return Err(problem(
                format!("variables.{i}.label"),
                t("Between 1 and 60 characters."),
            ));
        }
        clean.push(Variable {
            key,
            label,
            secret: v.secret,
        });
    }

    let mut tx = state.db.begin().await?;
    let before = variables(&mut tx, id).await?;
    // A value survives only if its placeholder still exists and does not switch between secret and plain.
    let kept = |key: &str, secret: bool| clean.iter().any(|v| v.key == key && v.secret == secret);
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, vals FROM variants WHERE profile_id = ?")
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
    for (variant_id, vals) in rows {
        let mut values: Map<String, Value> =
            serde_json::from_str(&vals).context("reading the stored values")?;
        values.retain(|key, _| kept(key, false));
        sqlx::query("UPDATE variants SET vals = ? WHERE id = ?")
            .bind(Value::Object(values).to_string())
            .bind(variant_id)
            .execute(&mut *tx)
            .await?;
    }
    for old in before.iter().filter(|v| v.secret && !kept(&v.key, true)) {
        sqlx::query(
            "DELETE FROM variant_secrets WHERE key = ? AND variant_id IN (SELECT id FROM variants WHERE profile_id = ?)",
        )
        .bind(&old.key)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE profiles SET variables = ?, updated_at = ? WHERE id = ?")
        .bind(serde_json::to_string(&clean).context("storing the placeholders")?)
        .bind(crate::db::now())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let detail = profiles::read_detail(&state, id).await?;
    let names: Vec<&str> = clean.iter().map(|v| v.key.as_str()).collect();
    let text = match names.is_empty() {
        true => t("Placeholders removed").to_owned(),
        false => tf("Placeholders set: {names}", &[("names", &names.join(", "))]),
    };
    audit::record(&user.name, Some((id, &detail.summary.name)), &text);
    Ok(Json(detail))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct VariantInput {
    name: String,
    #[serde(default)]
    #[schema(value_type = Object)]
    values: Map<String, Value>,
    /// Per secret placeholder the new value, `null` to delete; if absent, the stored one stays.
    #[serde(default)]
    #[schema(value_type = Object)]
    secrets: Map<String, Value>,
}

fn clean_value(key: &str, value: &Value) -> Result<Option<String>, ApiError> {
    let text = match value {
        Value::Null => return Ok(None),
        Value::String(s) => s,
        _ => return Err(problem(key, t("Text expected."))),
    };
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > 2000 {
        return Err(problem(key, t("At most 2000 characters.")));
    }
    Ok(Some(text.clone()))
}

/// Stores the values of a variant. Unknown keys are dropped.
async fn write(
    conn: &mut SqliteConnection,
    state: &AppState,
    profile_id: i64,
    variant_id: Option<i64>,
    input: &VariantInput,
) -> Result<(i64, String), ApiError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(problem("name", t("Between 1 and 60 characters.")));
    }
    let variables = variables(conn, profile_id).await?;
    let mut plain = Map::new();
    for v in variables.iter().filter(|v| !v.secret) {
        if let Some(value) = input.values.get(&v.key) {
            let value = clean_value(&v.key, value)?.map(|s| s.trim().to_owned());
            if let Some(value) = value.filter(|s| !s.is_empty()) {
                if value.chars().any(char::is_control) {
                    return Err(problem(
                        &v.key,
                        t("Contains control characters, which are not allowed."),
                    ));
                }
                plain.insert(v.key.clone(), Value::String(value));
            }
        }
    }
    let vals = Value::Object(plain).to_string();
    let taken = |e: sqlx::Error| match &e {
        sqlx::Error::Database(db) if db.is_unique_violation() => problem(
            "name",
            t("This profile already has a variant with this name."),
        ),
        _ => ApiError::from(e),
    };
    let id = match variant_id {
        Some(id) => {
            let done = sqlx::query(
                "UPDATE variants SET name = ?, vals = ? WHERE id = ? AND profile_id = ?",
            )
            .bind(&name)
            .bind(&vals)
            .bind(id)
            .bind(profile_id)
            .execute(&mut *conn)
            .await
            .map_err(taken)?;
            if done.rows_affected() == 0 {
                return Err(ApiError::NotFound);
            }
            id
        }
        None => {
            let (id,): (i64,) = sqlx::query_as(
                "INSERT INTO variants (profile_id, name, vals) VALUES (?, ?, ?) RETURNING id",
            )
            .bind(profile_id)
            .bind(&name)
            .bind(&vals)
            .fetch_one(&mut *conn)
            .await
            .map_err(taken)?;
            id
        }
    };
    for v in variables.iter().filter(|v| v.secret) {
        let Some(value) = input.secrets.get(&v.key) else {
            continue;
        };
        match (value.is_null(), clean_value(&v.key, value)?) {
            (true, _) => {
                sqlx::query("DELETE FROM variant_secrets WHERE variant_id = ? AND key = ?")
                    .bind(id)
                    .bind(&v.key)
                    .execute(&mut *conn)
                    .await?;
            }
            // An empty field in the form means “do not change”.
            (false, None) => {}
            (false, Some(text)) => {
                let sealed = state
                    .config
                    .master_key
                    .seal(&secret_context(id, &v.key), text.as_bytes())?;
                sqlx::query(
                    "INSERT INTO variant_secrets (variant_id, key, sealed) VALUES (?, ?, ?)
                     ON CONFLICT (variant_id, key) DO UPDATE SET sealed = excluded.sealed",
                )
                .bind(id)
                .bind(&v.key)
                .bind(sealed)
                .execute(&mut *conn)
                .await?;
            }
        }
    }
    Ok((id, name))
}

/// Creates a variant: one set of values for the placeholders, for a person, a device or a mailbox.
///
/// Values are not part of a version: a changed value takes effect with the next download.
#[utoipa::path(post, path = "/profiles/{id}/variants", tag = "Placeholders and variants", params(("id" = i64, Path, description = "Profile")), request_body = VariantInput, responses(
    (status = 201, description = "The whole profile after the change", body = ProfileDetail)
))]
async fn create(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<VariantInput>,
) -> Result<(StatusCode, Json<ProfileDetail>), ApiError> {
    let mut tx = state.db.begin().await?;
    let (_, name) = write(&mut tx, &state, id, None, &input).await?;
    tx.commit().await?;
    let detail = profiles::read_detail(&state, id).await?;
    audit::record(
        &user.name,
        Some((id, &detail.summary.name)),
        &tf("Variant created: {name}", &[("name", &name)]),
    );
    Ok((StatusCode::CREATED, Json(detail)))
}

/// Changes a variant. `values` replaces the ordinary values; in `secrets`, a value sets it, `null` deletes
/// it, and an absent key keeps what is stored.
#[utoipa::path(put, path = "/profiles/{id}/variants/{variant_id}", tag = "Placeholders and variants", params(("id" = i64, Path, description = "Profile"), ("variant_id" = i64, Path, description = "Variant")), request_body = VariantInput, responses(
    (status = 200, description = "The whole profile after the change", body = ProfileDetail)
))]
async fn update(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path((id, variant_id)): Path<(i64, i64)>,
    Json(input): Json<VariantInput>,
) -> Result<Json<ProfileDetail>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (_, name) = write(&mut tx, &state, id, Some(variant_id), &input).await?;
    tx.commit().await?;
    let detail = profiles::read_detail(&state, id).await?;
    // The entry says whether a secret value was among them; never the value itself.
    let text = match input
        .secrets
        .values()
        .any(|v| v.as_str().is_some_and(|s| !s.is_empty()))
    {
        true => tf(
            "Values of the variant changed: {name} (secret value set anew)",
            &[("name", &name)],
        ),
        false => tf("Values of the variant changed: {name}", &[("name", &name)]),
    };
    audit::record(&user.name, Some((id, &detail.summary.name)), &text);
    Ok(Json(detail))
}

/// Removes a variant together with its values and its download links.
#[utoipa::path(delete, path = "/profiles/{id}/variants/{variant_id}", tag = "Placeholders and variants", params(("id" = i64, Path, description = "Profile"), ("variant_id" = i64, Path, description = "Variant")), responses(
    (status = 200, description = "The whole profile after the change", body = ProfileDetail)
))]
async fn remove(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path((id, variant_id)): Path<(i64, i64)>,
) -> Result<Json<ProfileDetail>, ApiError> {
    let row: Option<(String,)> =
        sqlx::query_as("DELETE FROM variants WHERE id = ? AND profile_id = ? RETURNING name")
            .bind(variant_id)
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (name,) = row.ok_or(ApiError::NotFound)?;
    let detail = profiles::read_detail(&state, id).await?;
    audit::record(
        &user.name,
        Some((id, &detail.summary.name)),
        &tf("Variant removed: {name}", &[("name", &name)]),
    );
    Ok(Json(detail))
}
