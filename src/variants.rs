//! Varianten: Platzhalter eines Profils und die Sätze von Werten, die dafür eingesetzt werden.
//! Eine Variante ist zum Beispiel eine Person, ein Gerät oder ein Postfach.
//!
//! Die Werte gehören nicht zu einer Version. Sie werden bei jeder Auslieferung in die fertige Datei
//! eingesetzt und gelten deshalb sofort, ohne dass das Profil neu veröffentlicht wird.

use std::collections::{HashMap, HashSet};

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;

use crate::{
    AppState, audit,
    error::ApiError,
    payloads::{FieldError, valid_variable},
    profiles::{self, ProfileDetail},
    session::CurrentUser,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/profiles/{id}/variables", put(set_variables))
        .route("/profiles/{id}/variants", post(create))
        .route(
            "/profiles/{id}/variants/{variant_id}",
            put(update).delete(remove),
        )
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Variable {
    /// Name des Platzhalters, im Profil als `{{key}}`.
    pub key: String,
    pub label: String,
    /// Der Wert wird verschlüsselt gespeichert und nie wieder ausgegeben.
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Serialize)]
pub struct VariantOut {
    pub id: i64,
    pub name: String,
    pub values: Map<String, Value>,
    /// Namen der gespeicherten geheimen Werte.
    pub secrets: Vec<String>,
    /// Für jeden Platzhalter ist ein Wert da.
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
    Ok(serde_json::from_str(&json).context("gespeicherte Platzhalter lesen")?)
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
            serde_json::from_str(&vals).context("gespeicherte Werte lesen")?;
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

/// Name und entschlüsselte Werte einer Variante, bereit zum Einsetzen.
/// Fehlt ein Wert, gibt es einen Konflikt mit einer Meldung, die Variante und Platzhalter nennt.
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
        serde_json::from_str(&vals).context("gespeicherte Werte lesen")?;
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
                    Some(String::from_utf8(opened).context("geheimer Wert ist kein UTF-8")?)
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
                return Err(ApiError::Conflict(format!(
                    "Für „{name}“ fehlt noch der Wert für „{}“.",
                    variable.label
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

#[derive(Debug, Deserialize)]
struct VariablesInput {
    variables: Vec<Variable>,
}

/// Legt fest, welche Platzhalter das Profil kennt. Werte zu entfernten Platzhaltern werden gelöscht.
async fn set_variables(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<VariablesInput>,
) -> Result<Json<ProfileDetail>, ApiError> {
    if input.variables.len() > 20 {
        return Err(problem("variables", "Höchstens 20 Platzhalter."));
    }
    let mut seen = HashSet::new();
    let mut clean = Vec::new();
    for (i, v) in input.variables.into_iter().enumerate() {
        let key = v.key.trim().to_owned();
        let label = v.label.trim().to_owned();
        if !valid_variable(&key) {
            return Err(problem(
                format!("variables.{i}.key"),
                "Nur Kleinbuchstaben, Ziffern und Unterstrich, höchstens 30 Zeichen.",
            ));
        }
        if !seen.insert(key.clone()) {
            return Err(problem(format!("variables.{i}.key"), "Gibt es schon."));
        }
        if label.is_empty() || label.chars().count() > 60 {
            return Err(problem(
                format!("variables.{i}.label"),
                "Zwischen 1 und 60 Zeichen.",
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
    // Ein Wert bleibt nur, wenn es den Platzhalter weiter gibt und er nicht zwischen geheim und offen wechselt.
    let kept = |key: &str, secret: bool| clean.iter().any(|v| v.key == key && v.secret == secret);
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, vals FROM variants WHERE profile_id = ?")
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
    for (variant_id, vals) in rows {
        let mut values: Map<String, Value> =
            serde_json::from_str(&vals).context("gespeicherte Werte lesen")?;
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
        .bind(serde_json::to_string(&clean).context("Platzhalter speichern")?)
        .bind(crate::db::now())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let detail = profiles::read_detail(&state.db, id).await?;
    let names: Vec<&str> = clean.iter().map(|v| v.key.as_str()).collect();
    let text = match names.is_empty() {
        true => "Platzhalter entfernt".to_owned(),
        false => format!("Platzhalter festgelegt: {}", names.join(", ")),
    };
    audit::record(
        &state.db,
        &user.name,
        Some((id, &detail.summary.name)),
        &text,
    )
    .await;
    Ok(Json(detail))
}

#[derive(Debug, Deserialize)]
struct VariantInput {
    name: String,
    #[serde(default)]
    values: Map<String, Value>,
    /// Je geheimem Platzhalter der neue Wert, `null` zum Löschen; fehlt er, bleibt der gespeicherte.
    #[serde(default)]
    secrets: Map<String, Value>,
}

fn clean_value(key: &str, value: &Value) -> Result<Option<String>, ApiError> {
    let text = match value {
        Value::Null => return Ok(None),
        Value::String(s) => s,
        _ => return Err(problem(key, "Text erwartet.")),
    };
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > 2000 {
        return Err(problem(key, "Höchstens 2000 Zeichen."));
    }
    Ok(Some(text.clone()))
}

/// Speichert die Werte einer Variante. Unbekannte Schlüssel werden verworfen.
async fn write(
    conn: &mut SqliteConnection,
    state: &AppState,
    profile_id: i64,
    variant_id: Option<i64>,
    input: &VariantInput,
) -> Result<(i64, String), ApiError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(problem("name", "Zwischen 1 und 60 Zeichen."));
    }
    let variables = variables(conn, profile_id).await?;
    let mut plain = Map::new();
    for v in variables.iter().filter(|v| !v.secret) {
        if let Some(value) = input.values.get(&v.key) {
            let value = clean_value(&v.key, value)?.map(|s| s.trim().to_owned());
            if let Some(value) = value.filter(|s| !s.is_empty()) {
                if value.chars().any(char::is_control) {
                    return Err(problem(&v.key, "Enthält unzulässige Steuerzeichen."));
                }
                plain.insert(v.key.clone(), Value::String(value));
            }
        }
    }
    let vals = Value::Object(plain).to_string();
    let taken = |e: sqlx::Error| match &e {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            problem("name", "Diese Variante gibt es in diesem Profil schon.")
        }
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
            // Ein leeres Feld im Formular heißt „nicht ändern“.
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

async fn create(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<VariantInput>,
) -> Result<(StatusCode, Json<ProfileDetail>), ApiError> {
    let mut tx = state.db.begin().await?;
    let (_, name) = write(&mut tx, &state, id, None, &input).await?;
    tx.commit().await?;
    let detail = profiles::read_detail(&state.db, id).await?;
    audit::record(
        &state.db,
        &user.name,
        Some((id, &detail.summary.name)),
        &format!("Variante angelegt: {name}"),
    )
    .await;
    Ok((StatusCode::CREATED, Json(detail)))
}

async fn update(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path((id, variant_id)): Path<(i64, i64)>,
    Json(input): Json<VariantInput>,
) -> Result<Json<ProfileDetail>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (_, name) = write(&mut tx, &state, id, Some(variant_id), &input).await?;
    tx.commit().await?;
    let detail = profiles::read_detail(&state.db, id).await?;
    // Ob ein geheimer Wert dabei war, steht im Eintrag; der Wert nie.
    let secrets = match input
        .secrets
        .values()
        .any(|v| v.as_str().is_some_and(|s| !s.is_empty()))
    {
        true => " (geheimer Wert neu gesetzt)",
        false => "",
    };
    audit::record(
        &state.db,
        &user.name,
        Some((id, &detail.summary.name)),
        &format!("Werte der Variante geändert: {name}{secrets}"),
    )
    .await;
    Ok(Json(detail))
}

/// Entfernt eine Variante samt ihren Werten und ihren Download-Links.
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
    let detail = profiles::read_detail(&state.db, id).await?;
    audit::record(
        &state.db,
        &user.name,
        Some((id, &detail.summary.name)),
        &format!("Variante entfernt: {name}"),
    )
    .await;
    Ok(Json(detail))
}
