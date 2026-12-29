//! Profile, ihre Entwürfe und veröffentlichten Versionen: Ablage und Schnittstelle.

use std::collections::{HashMap, HashSet};

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{SqliteConnection, SqlitePool};

use crate::{
    AppState, audit,
    crypto::{MasterKey, new_uuid},
    db::now,
    error::ApiError,
    payloads::{self, FieldError, Kind},
    render::{self, PayloadData, SecretMap, Secrets, Snapshot, Stamp},
    session::CurrentUser,
    variants::{self, Variable, VariantOut},
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/payload-kinds", get(kinds))
        .route("/profiles", get(list).post(create))
        .route("/profiles/{id}", get(detail).put(update).delete(delete))
        .route("/profiles/{id}/archive", post(archive))
        .route("/profiles/{id}/duplicate", post(duplicate))
        .route("/profiles/{id}/payloads", post(add_payload))
        .route(
            "/profiles/{id}/payloads/{payload_id}",
            put(update_payload).delete(delete_payload),
        )
        .route("/profiles/{id}/preview", get(preview_draft))
        .route("/profiles/{id}/publish", post(publish))
        .route(
            "/profiles/{id}/versions/{number}/preview",
            get(preview_version),
        )
        .route(
            "/profiles/{id}/versions/{number}/download",
            get(download_version),
        )
}

// ---------------------------------------------------------------- Ausgabe

#[derive(Debug, Serialize)]
pub struct ProfileSummary {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub organization: String,
    /// Tag (JJJJ-MM-TT), an dem das Gerät das Profil von selbst entfernt.
    pub removal_date: Option<String>,
    /// Text, den das Gerät vor der Installation anzeigt.
    pub consent_text: String,
    pub identifier: String,
    /// Der Entwurf weicht vom zuletzt veröffentlichten Stand ab.
    pub draft_dirty: bool,
    pub archived: bool,
    pub updated_at: i64,
    pub payload_count: i64,
    pub latest_version: Option<i64>,
    pub published_at: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct PayloadOut {
    pub id: i64,
    /// Darauf zeigen Verweise anderer Inhalte, zum Beispiel ein VPN auf sein Zertifikat.
    pub uuid: String,
    pub kind: String,
    pub title: String,
    pub fields: Map<String, Value>,
    /// Namen der gesetzten Geheimnisse. Die Werte verlassen den Dienst nur im fertigen Profil.
    pub secrets: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct VersionOut {
    pub number: i64,
    pub note: String,
    pub published_at: i64,
    pub published_by: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProfileDetail {
    #[serde(flatten)]
    pub summary: ProfileSummary,
    pub payloads: Vec<PayloadOut>,
    pub versions: Vec<VersionOut>,
    /// Platzhalter des Profils; mit ihnen gibt es das Profil in Varianten.
    pub variables: Vec<Variable>,
    pub variants: Vec<VariantOut>,
}

type SummaryRow = (
    i64,
    String,
    String,
    String,
    String,
    bool,
    Option<i64>,
    i64,
    i64,
    Option<i64>,
    Option<i64>,
    Option<String>,
    String,
);

const SUMMARY_SQL: &str =
    "SELECT p.id, p.name, p.description, p.organization, p.identifier, p.draft_dirty,
            p.archived_at, p.updated_at,
            (SELECT COUNT(*) FROM payloads x WHERE x.profile_id = p.id),
            (SELECT MAX(number) FROM profile_versions v WHERE v.profile_id = p.id),
            (SELECT MAX(published_at) FROM profile_versions v WHERE v.profile_id = p.id),
            p.removal_date, p.consent_text
     FROM profiles p";

fn summary(row: SummaryRow) -> ProfileSummary {
    ProfileSummary {
        id: row.0,
        name: row.1,
        description: row.2,
        organization: row.3,
        identifier: row.4,
        draft_dirty: row.5,
        archived: row.6.is_some(),
        updated_at: row.7,
        payload_count: row.8,
        latest_version: row.9,
        published_at: row.10,
        removal_date: row.11,
        consent_text: row.12,
    }
}

// ---------------------------------------------------------------- Ablage

/// Name, Beschreibung, Organisation, Bezeichner, UUID, Datum zum Entfernen, Hinweistext.
type DraftRow = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    String,
);

/// Der Entwurf eines Profils: Stand ohne Geheimnisse, dazu die Zeilen-IDs der Payloads in derselben Reihenfolge.
pub(crate) async fn load_draft(
    conn: &mut SqliteConnection,
    id: i64,
) -> Result<(Snapshot, Vec<i64>), ApiError> {
    let profile: Option<DraftRow> = sqlx::query_as(
        "SELECT name, description, organization, identifier, uuid, removal_date, consent_text
         FROM profiles WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let (name, description, organization, identifier, uuid, removal_date, consent_text) =
        profile.ok_or(ApiError::NotFound)?;

    let rows: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT id, kind, uuid, fields FROM payloads WHERE profile_id = ? ORDER BY position, id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let secret_rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT s.payload_id, s.field FROM payload_secrets s JOIN payloads x ON x.id = s.payload_id
         WHERE x.profile_id = ? ORDER BY s.field",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let mut names: HashMap<i64, Vec<String>> = HashMap::new();
    for (payload_id, field) in secret_rows {
        names.entry(payload_id).or_default().push(field);
    }

    let mut ids = Vec::new();
    let mut payloads = Vec::new();
    for (payload_id, kind, uuid, fields) in rows {
        ids.push(payload_id);
        payloads.push(PayloadData {
            kind,
            uuid,
            fields: serde_json::from_str(&fields).context("gespeicherte Felder lesen")?,
            secrets: names.remove(&payload_id).unwrap_or_default(),
            marks: HashMap::new(),
        });
    }
    Ok((
        Snapshot {
            name,
            description,
            organization,
            identifier,
            uuid,
            removal_date,
            consent_text,
            payloads,
        },
        ids,
    ))
}

pub(crate) fn secret_context(payload_uuid: &str, field: &str) -> String {
    format!("payload:{payload_uuid}:{field}")
}

fn version_context(profile_uuid: &str, number: i64) -> String {
    format!("version:{profile_uuid}:{number}")
}

/// Entschlüsselt alle Geheimnisse des Entwurfs.
pub(crate) async fn load_secrets(
    conn: &mut SqliteConnection,
    key: &MasterKey,
    id: i64,
) -> Result<SecretMap, ApiError> {
    let rows: Vec<(String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT x.uuid, s.field, s.sealed FROM payload_secrets s JOIN payloads x ON x.id = s.payload_id
         WHERE x.profile_id = ?",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let mut map = SecretMap::new();
    for (uuid, field, sealed) in rows {
        let plain = key.open(&secret_context(&uuid, &field), &sealed)?;
        let text = String::from_utf8(plain).context("Geheimnis ist kein Text")?;
        map.entry(uuid).or_default().insert(field, text);
    }
    Ok(map)
}

pub(crate) async fn touch(conn: &mut SqliteConnection, id: i64) -> Result<(), ApiError> {
    let done = sqlx::query("UPDATE profiles SET draft_dirty = 1, updated_at = ? WHERE id = ?")
        .bind(now())
        .bind(id)
        .execute(&mut *conn)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(())
}

pub(crate) async fn write_secrets(
    conn: &mut SqliteConnection,
    key: &MasterKey,
    payload_id: i64,
    payload_uuid: &str,
    checked: &payloads::Checked,
) -> Result<(), ApiError> {
    for field in &checked.clear {
        sqlx::query("DELETE FROM payload_secrets WHERE payload_id = ? AND field = ?")
            .bind(payload_id)
            .bind(field)
            .execute(&mut *conn)
            .await?;
    }
    for (field, value) in &checked.set {
        let sealed = key.seal(&secret_context(payload_uuid, field), value.as_bytes())?;
        sqlx::query(
            "INSERT INTO payload_secrets (payload_id, field, sealed) VALUES (?, ?, ?)
             ON CONFLICT (payload_id, field) DO UPDATE SET sealed = excluded.sealed",
        )
        .bind(payload_id)
        .bind(field)
        .bind(sealed)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

pub(crate) async fn read_detail(pool: &SqlitePool, id: i64) -> Result<ProfileDetail, ApiError> {
    let mut conn = pool.acquire().await?;
    let row: Option<SummaryRow> = sqlx::query_as(&format!("{SUMMARY_SQL} WHERE p.id = ?"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    let summary = summary(row.ok_or(ApiError::NotFound)?);
    let (draft, ids) = load_draft(&mut conn, id).await?;
    let payloads = draft
        .payloads
        .into_iter()
        .zip(ids)
        .map(|(p, id)| PayloadOut {
            id,
            uuid: p.uuid,
            title: payloads::kind(&p.kind)
                .map(|k| k.title(&p.fields))
                .unwrap_or_else(|| p.kind.clone()),
            kind: p.kind,
            fields: p.fields,
            secrets: p.secrets,
        })
        .collect();
    let versions: Vec<(i64, String, i64, Option<String>)> = sqlx::query_as(
        "SELECT v.number, v.note, v.published_at, u.name
         FROM profile_versions v LEFT JOIN users u ON u.id = v.published_by
         WHERE v.profile_id = ? ORDER BY v.number DESC",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let variables = variants::variables(&mut conn, id).await?;
    let variants = variants::list(&mut conn, id, &variables).await?;
    Ok(ProfileDetail {
        summary,
        payloads,
        versions: versions
            .into_iter()
            .map(|(number, note, published_at, published_by)| VersionOut {
                number,
                note,
                published_at,
                published_by,
            })
            .collect(),
        variables,
        variants,
    })
}

// ---------------------------------------------------------------- Profile

async fn kinds(_: CurrentUser) -> Json<&'static [Kind]> {
    Json(payloads::kinds())
}

async fn list(
    _: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<ProfileSummary>>, ApiError> {
    let rows: Vec<SummaryRow> = sqlx::query_as(&format!(
        "{SUMMARY_SQL} ORDER BY p.name COLLATE NOCASE, p.id"
    ))
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.into_iter().map(summary).collect()))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ProfileInput {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) organization: String,
    #[serde(default)]
    pub(crate) removal_date: Option<String>,
    #[serde(default)]
    pub(crate) consent_text: String,
}

impl ProfileInput {
    pub(crate) fn checked(self) -> Result<Self, ApiError> {
        let clean = Self {
            name: self.name.trim().to_owned(),
            description: self.description.trim().to_owned(),
            organization: self.organization.trim().to_owned(),
            removal_date: self
                .removal_date
                .map(|d| d.trim().to_owned())
                .filter(|d| !d.is_empty()),
            consent_text: self.consent_text.trim().to_owned(),
        };
        let mut errors = Vec::new();
        let mut problem = |field: &str, message: &str| {
            errors.push(FieldError {
                field: field.into(),
                message: message.into(),
            })
        };
        if clean.name.is_empty() {
            problem("name", "Pflichtfeld.");
        } else if clean.name.chars().count() > 100 {
            problem("name", "Höchstens 100 Zeichen.");
        }
        if clean.description.chars().count() > 1000 {
            problem("description", "Höchstens 1000 Zeichen.");
        }
        if clean.organization.chars().count() > 100 {
            problem("organization", "Höchstens 100 Zeichen.");
        }
        if clean.consent_text.chars().count() > 2000 {
            problem("consent_text", "Höchstens 2000 Zeichen.");
        }
        if let Some(date) = &clean.removal_date {
            match render::day_to_unix(date) {
                None => problem("removal_date", "Datum im Format JJJJ-MM-TT erwartet."),
                Some(t) if t <= now() => {
                    problem("removal_date", "Das Datum muss in der Zukunft liegen.")
                }
                Some(_) => {}
            }
        }
        if errors.is_empty() {
            Ok(clean)
        } else {
            Err(ApiError::Invalid(errors))
        }
    }
}

/// Bezeichner aus dem umgedrehten Hostnamen des Portals, zum Beispiel `org.example.mopo.<uuid>`.
fn new_identifier(state: &AppState, uuid: &str) -> String {
    let prefix = match state.config.public_url.host() {
        Some(url::Host::Domain(domain)) if domain.contains('.') => {
            domain.split('.').rev().collect::<Vec<_>>().join(".")
        }
        _ => "mopo".to_owned(),
    };
    format!("{prefix}.{}", uuid.to_lowercase())
}

pub(crate) async fn insert_profile(
    conn: &mut SqliteConnection,
    state: &AppState,
    input: &ProfileInput,
) -> Result<(i64, String), ApiError> {
    let uuid = new_uuid();
    let t = now();
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO profiles (name, description, organization, removal_date, consent_text, identifier, uuid, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(&input.name)
    .bind(&input.description)
    .bind(&input.organization)
    .bind(&input.removal_date)
    .bind(&input.consent_text)
    .bind(new_identifier(state, &uuid))
    .bind(&uuid)
    .bind(t)
    .bind(t)
    .fetch_one(&mut *conn)
    .await?;
    Ok((id, uuid))
}

async fn create(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Json(input): Json<ProfileInput>,
) -> Result<(StatusCode, Json<ProfileDetail>), ApiError> {
    let input = input.checked()?;
    let mut conn = state.db.acquire().await?;
    let (id, _) = insert_profile(&mut conn, &state, &input).await?;
    drop(conn);
    audit::record(
        &state.db,
        &user.name,
        Some((id, &input.name)),
        "Profil angelegt",
    )
    .await;
    Ok((StatusCode::CREATED, Json(read_detail(&state.db, id).await?)))
}

async fn detail(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ProfileDetail>, ApiError> {
    Ok(Json(read_detail(&state.db, id).await?))
}

async fn update(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<ProfileInput>,
) -> Result<Json<ProfileDetail>, ApiError> {
    let input = input.checked()?;
    let done = sqlx::query(
        "UPDATE profiles SET name = ?, description = ?, organization = ?, removal_date = ?, consent_text = ?,
                draft_dirty = 1, updated_at = ?
         WHERE id = ?",
    )
    .bind(&input.name)
    .bind(&input.description)
    .bind(&input.organization)
    .bind(&input.removal_date)
    .bind(&input.consent_text)
    .bind(now())
    .bind(id)
    .execute(&state.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    audit::record(
        &state.db,
        &user.name,
        Some((id, &input.name)),
        "Allgemeine Angaben geändert",
    )
    .await;
    Ok(Json(read_detail(&state.db, id).await?))
}

#[derive(Debug, Deserialize)]
struct ArchiveInput {
    archived: bool,
}

async fn archive(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<ArchiveInput>,
) -> Result<Json<ProfileDetail>, ApiError> {
    let done = sqlx::query("UPDATE profiles SET archived_at = ? WHERE id = ?")
        .bind(input.archived.then(now))
        .bind(id)
        .execute(&state.db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    let detail = read_detail(&state.db, id).await?;
    let text = if input.archived {
        "Profil archiviert"
    } else {
        "Profil wiederhergestellt"
    };
    audit::record(
        &state.db,
        &user.name,
        Some((id, &detail.summary.name)),
        text,
    )
    .await;
    Ok(Json(detail))
}

/// Löschen geht nur, solange nichts veröffentlicht wurde. Danach kann ein Gerät das Profil tragen;
/// dann wird archiviert statt gelöscht.
async fn delete(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.begin().await?;
    let (versions,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM profile_versions WHERE profile_id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if versions > 0 {
        return Err(ApiError::Conflict(
            "Das Profil wurde schon veröffentlicht. Es lässt sich archivieren, aber nicht löschen."
                .into(),
        ));
    }
    let deleted: Option<(String,)> =
        sqlx::query_as("DELETE FROM profiles WHERE id = ? RETURNING name")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let (name,) = deleted.ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    // Ohne Profil-ID: die Zeile gibt es nicht mehr, der Name bleibt im Eintrag lesbar.
    audit::record(
        &state.db,
        &user.name,
        None,
        &format!("Profil „{name}“ gelöscht"),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Kopiert den Entwurf in ein neues Profil mit eigenem Bezeichner und eigenen UUIDs,
/// sodass beide nebeneinander auf einem Gerät liegen können.
async fn duplicate(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<(StatusCode, Json<ProfileDetail>), ApiError> {
    let key = &state.config.master_key;
    let mut tx = state.db.begin().await?;
    let (draft, _) = load_draft(&mut tx, id).await?;
    let secrets = load_secrets(&mut tx, key, id).await?;

    let input = ProfileInput {
        name: format!("Kopie von {}", draft.name)
            .chars()
            .take(100)
            .collect(),
        description: draft.description.clone(),
        organization: draft.organization.clone(),
        removal_date: draft.removal_date.clone(),
        consent_text: draft.consent_text.clone(),
    };
    let (new_id, _) = insert_profile(&mut tx, &state, &input).await?;
    // Platzhalter gehören zum Aufbau des Profils und ziehen mit; die Varianten und ihre Werte nicht.
    sqlx::query("UPDATE profiles SET variables = (SELECT variables FROM profiles WHERE id = ?) WHERE id = ?")
        .bind(id)
        .bind(new_id)
        .execute(&mut *tx)
        .await?;
    // Die Kopie bekommt eigene UUIDs; Verweise zwischen den Inhalten ziehen mit um.
    let uuids: HashMap<&str, String> = draft
        .payloads
        .iter()
        .map(|p| (p.uuid.as_str(), new_uuid()))
        .collect();
    for (position, payload) in draft.payloads.iter().enumerate() {
        let uuid = uuids[payload.uuid.as_str()].clone();
        let mut fields = payload.fields.clone();
        if let Some(kind) = payloads::kind(&payload.kind) {
            for field in &kind.fields {
                if !matches!(field.input, payloads::Input::Ref { .. }) {
                    continue;
                }
                let target = fields
                    .get(field.key)
                    .and_then(Value::as_str)
                    .and_then(|old| uuids.get(old));
                if let Some(new) = target {
                    fields.insert(field.key.to_owned(), Value::String(new.clone()));
                }
            }
        }
        let (payload_id,): (i64,) = sqlx::query_as(
            "INSERT INTO payloads (profile_id, kind, uuid, position, fields) VALUES (?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(new_id)
        .bind(&payload.kind)
        .bind(&uuid)
        .bind(position as i64)
        .bind(Value::Object(fields).to_string())
        .fetch_one(&mut *tx)
        .await?;
        let copied = payloads::Checked {
            set: secrets.get(&payload.uuid).cloned().unwrap_or_default(),
            ..Default::default()
        };
        write_secrets(&mut tx, key, payload_id, &uuid, &copied).await?;
    }
    tx.commit().await?;
    audit::record(
        &state.db,
        &user.name,
        Some((new_id, &input.name)),
        &format!("Als Kopie von „{}“ angelegt", draft.name),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(read_detail(&state.db, new_id).await?),
    ))
}

// ---------------------------------------------------------------- Payloads

/// UUID und Art der übrigen Inhalte eines Profils; darauf dürfen Verweise zeigen.
pub(crate) async fn other_payloads(
    conn: &mut SqliteConnection,
    profile_id: i64,
    except: Option<i64>,
) -> Result<Vec<(String, String)>, ApiError> {
    Ok(
        sqlx::query_as("SELECT uuid, kind FROM payloads WHERE profile_id = ? AND id IS NOT ?")
            .bind(profile_id)
            .bind(except)
            .fetch_all(&mut *conn)
            .await?,
    )
}

#[derive(Debug, Deserialize)]
struct PayloadInput {
    /// Nur beim Anlegen; die Art eines Payloads ändert sich danach nicht.
    #[serde(default)]
    kind: String,
    #[serde(default)]
    fields: Map<String, Value>,
    #[serde(default)]
    secrets: Map<String, Value>,
}

async fn add_payload(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<PayloadInput>,
) -> Result<(StatusCode, Json<ProfileDetail>), ApiError> {
    let kind = payloads::kind(&input.kind)
        .ok_or_else(|| ApiError::BadRequest("Unbekannte Art.".into()))?;
    let mut tx = state.db.begin().await?;
    let others = other_payloads(&mut tx, id, None).await?;
    let checked = payloads::check(
        kind,
        &input.fields,
        &input.secrets,
        &HashSet::new(),
        &others,
    )
    .map_err(ApiError::Invalid)?;
    touch(&mut tx, id).await?;
    let uuid = new_uuid();
    let (payload_id,): (i64,) = sqlx::query_as(
        "INSERT INTO payloads (profile_id, kind, uuid, position, fields)
         VALUES (?, ?, ?, (SELECT COALESCE(MAX(position), -1) + 1 FROM payloads WHERE profile_id = ?), ?)
         RETURNING id",
    )
    .bind(id)
    .bind(kind.id)
    .bind(&uuid)
    .bind(id)
    .bind(Value::Object(checked.fields.clone()).to_string())
    .fetch_one(&mut *tx)
    .await?;
    write_secrets(
        &mut tx,
        &state.config.master_key,
        payload_id,
        &uuid,
        &checked,
    )
    .await?;
    tx.commit().await?;
    let detail = read_detail(&state.db, id).await?;
    let text = format!("Inhalt hinzugefügt: {}", kind.title(&checked.fields));
    audit::record(
        &state.db,
        &user.name,
        Some((id, &detail.summary.name)),
        &text,
    )
    .await;
    Ok((StatusCode::CREATED, Json(detail)))
}

async fn update_payload(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path((id, payload_id)): Path<(i64, i64)>,
    Json(input): Json<PayloadInput>,
) -> Result<Json<ProfileDetail>, ApiError> {
    let mut tx = state.db.begin().await?;
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT kind, uuid FROM payloads WHERE id = ? AND profile_id = ?")
            .bind(payload_id)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let (kind, uuid) = row.ok_or(ApiError::NotFound)?;
    let kind = payloads::kind(&kind).context("gespeicherte Art ist unbekannt")?;
    let stored: Vec<(String,)> =
        sqlx::query_as("SELECT field FROM payload_secrets WHERE payload_id = ?")
            .bind(payload_id)
            .fetch_all(&mut *tx)
            .await?;
    let stored: HashSet<String> = stored.into_iter().map(|(f,)| f).collect();
    let others = other_payloads(&mut tx, id, Some(payload_id)).await?;
    let checked = payloads::check(kind, &input.fields, &input.secrets, &stored, &others)
        .map_err(ApiError::Invalid)?;

    sqlx::query("UPDATE payloads SET fields = ? WHERE id = ?")
        .bind(Value::Object(checked.fields.clone()).to_string())
        .bind(payload_id)
        .execute(&mut *tx)
        .await?;
    write_secrets(
        &mut tx,
        &state.config.master_key,
        payload_id,
        &uuid,
        &checked,
    )
    .await?;
    touch(&mut tx, id).await?;
    tx.commit().await?;
    let detail = read_detail(&state.db, id).await?;
    // Ob ein Passwort gesetzt oder entfernt wurde, steht im Eintrag; der Wert nie.
    let secrets = match (checked.set.is_empty(), checked.clear.is_empty()) {
        (true, true) => "",
        (false, _) => " (Passwort oder geheime Datei neu gesetzt)",
        (true, false) => " (Passwort entfernt)",
    };
    let text = format!("Inhalt geändert: {}{secrets}", kind.title(&checked.fields));
    audit::record(
        &state.db,
        &user.name,
        Some((id, &detail.summary.name)),
        &text,
    )
    .await;
    Ok(Json(detail))
}

async fn delete_payload(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path((id, payload_id)): Path<(i64, i64)>,
) -> Result<Json<ProfileDetail>, ApiError> {
    let mut tx = state.db.begin().await?;
    let deleted: Option<(String, String)> = sqlx::query_as(
        "DELETE FROM payloads WHERE id = ? AND profile_id = ? RETURNING kind, fields",
    )
    .bind(payload_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let (kind, fields) = deleted.ok_or(ApiError::NotFound)?;
    touch(&mut tx, id).await?;
    tx.commit().await?;
    let detail = read_detail(&state.db, id).await?;
    let title = match (
        payloads::kind(&kind),
        serde_json::from_str::<Map<String, Value>>(&fields),
    ) {
        (Some(k), Ok(f)) => k.title(&f),
        _ => kind,
    };
    let text = format!("Inhalt entfernt: {title}");
    audit::record(
        &state.db,
        &user.name,
        Some((id, &detail.summary.name)),
        &text,
    )
    .await;
    Ok(Json(detail))
}

// ---------------------------------------------------------------- Versionen

fn xml_response(bytes: Vec<u8>) -> Result<Json<Value>, ApiError> {
    let xml = String::from_utf8(bytes).context("Profil ist kein UTF-8")?;
    Ok(Json(json!({ "xml": xml })))
}

/// Ein Platzhalter, der in den Inhalten vorkommt, aber nicht festgelegt ist.
fn unknown_placeholder(
    draft: &Snapshot,
    secrets: &SecretMap,
    known: &[Variable],
) -> Option<String> {
    fn texts<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
        match value {
            Value::String(s) => out.push(s),
            Value::Array(items) => items.iter().for_each(|v| texts(v, out)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    for payload in &draft.payloads {
        // Dateien (Objekte mit Name und Inhalt) bleiben außen vor.
        payload.fields.values().for_each(|v| texts(v, &mut all));
        if let Some(own) = secrets.get(&payload.uuid) {
            all.extend(own.values().map(String::as_str));
        }
    }
    all.into_iter()
        .flat_map(payloads::placeholders)
        .find(|key| !known.iter().any(|v| v.key == *key))
        .map(str::to_owned)
}

/// Trägt je Geheimnis einen Fingerabdruck ein, damit sich Versionen vergleichen lassen.
pub(crate) fn mark_secrets(draft: &mut Snapshot, secrets: &SecretMap, key: &MasterKey) {
    for payload in &mut draft.payloads {
        if let Some(own) = secrets.get(&payload.uuid) {
            payload.marks = own
                .iter()
                .map(|(field, value)| {
                    let mark =
                        key.fingerprint(&secret_context(&payload.uuid, field), value.as_bytes());
                    (field.clone(), mark)
                })
                .collect();
        }
    }
}

/// Der Entwurf als Profil, mit geschwärzten Passwörtern.
async fn preview_draft(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let mut conn = state.db.acquire().await?;
    let (draft, _) = load_draft(&mut conn, id).await?;
    xml_response(render::render(&draft, Secrets::Redacted, None)?)
}

#[derive(Debug, Default, Deserialize)]
struct PublishInput {
    #[serde(default)]
    note: String,
}

/// Macht aus dem Entwurf die nächste, unveränderliche Version.
async fn publish(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<PublishInput>,
) -> Result<(StatusCode, Json<ProfileDetail>), ApiError> {
    let key = &state.config.master_key;
    let note: String = input.note.trim().chars().take(500).collect();

    let mut tx = state.db.begin().await?;
    let (draft, _) = load_draft(&mut tx, id).await?;
    let (dirty, latest): (bool, Option<i64>) = sqlx::query_as(
        "SELECT draft_dirty, (SELECT MAX(number) FROM profile_versions WHERE profile_id = profiles.id)
         FROM profiles WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if draft.payloads.is_empty() {
        return Err(ApiError::Conflict(
            "Das Profil hat noch keine Inhalte.".into(),
        ));
    }
    if let (false, Some(latest)) = (dirty, latest) {
        return Err(ApiError::Conflict(format!(
            "Seit Version {latest} hat sich nichts geändert."
        )));
    }
    // Die Regeln können seit dem Speichern strenger geworden sein; veröffentlicht wird nur, was heute gilt.
    if draft
        .removal_date
        .as_deref()
        .and_then(render::day_to_unix)
        .is_some_and(|t| t <= now())
    {
        return Err(ApiError::Conflict(
            "Das Datum zum Entfernen liegt in der Vergangenheit. Bitte unter „Allgemein“ ändern."
                .into(),
        ));
    }
    let all: Vec<(String, String)> = draft
        .payloads
        .iter()
        .map(|p| (p.uuid.clone(), p.kind.clone()))
        .collect();
    for payload in &draft.payloads {
        let kind = payloads::kind(&payload.kind).context("gespeicherte Art ist unbekannt")?;
        let stored: HashSet<String> = payload.secrets.iter().cloned().collect();
        if payloads::check(kind, &payload.fields, &Map::new(), &stored, &all).is_err() {
            return Err(ApiError::Conflict(format!(
                "„{}“ ist unvollständig. Bitte öffnen und speichern.",
                kind.title(&payload.fields)
            )));
        }
    }

    let secrets = load_secrets(&mut tx, key, id).await?;
    let known = variants::variables(&mut tx, id).await?;
    if let Some(unknown) = unknown_placeholder(&draft, &secrets, &known) {
        return Err(ApiError::Conflict(format!(
            "Der Platzhalter {{{{{unknown}}}}} ist nicht festgelegt. Bitte unter „Varianten“ festlegen oder aus dem Inhalt entfernen."
        )));
    }
    let mut draft = draft;
    mark_secrets(&mut draft, &secrets, key);
    let stamp = Stamp {
        number: latest.unwrap_or(0) + 1,
        published_at: now(),
    };
    let profile = render::render(&draft, Secrets::Real(&secrets), Some(stamp))?;
    sqlx::query(
        "INSERT INTO profile_versions (profile_id, number, note, published_at, published_by, snapshot, sealed)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(stamp.number)
    .bind(&note)
    .bind(stamp.published_at)
    .bind(user.id)
    .bind(serde_json::to_string(&draft).context("Stand speichern")?)
    .bind(key.seal(&version_context(&draft.uuid, stamp.number), &profile)?)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE profiles SET draft_dirty = 0 WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let text = match note.is_empty() {
        true => format!("Version {} veröffentlicht", stamp.number),
        false => format!("Version {} veröffentlicht: {note}", stamp.number),
    };
    audit::record(&state.db, &user.name, Some((id, &draft.name)), &text).await;
    Ok((StatusCode::CREATED, Json(read_detail(&state.db, id).await?)))
}

async fn preview_version(
    _: CurrentUser,
    State(state): State<AppState>,
    Path((id, number)): Path<(i64, i64)>,
) -> Result<Json<Value>, ApiError> {
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT snapshot, published_at FROM profile_versions WHERE profile_id = ? AND number = ?",
    )
    .bind(id)
    .bind(number)
    .fetch_optional(&state.db)
    .await?;
    let (snapshot, published_at) = row.ok_or(ApiError::NotFound)?;
    let snapshot: Snapshot =
        serde_json::from_str(&snapshot).context("gespeicherten Stand lesen")?;
    xml_response(render::render(
        &snapshot,
        Secrets::Redacted,
        Some(Stamp {
            number,
            published_at,
        }),
    )?)
}

/// Dateiname aus dem Profilnamen, nur mit Zeichen, die in jedem Header und Dateisystem gehen.
fn file_name(name: &str, number: i64) -> String {
    let mut slug = String::new();
    for c in name.chars() {
        let mapped = match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' => c.to_string(),
            'ä' => "ae".into(),
            'ö' => "oe".into(),
            'ü' => "ue".into(),
            'Ä' => "Ae".into(),
            'Ö' => "Oe".into(),
            'Ü' => "Ue".into(),
            'ß' => "ss".into(),
            _ => "-".into(),
        };
        if mapped != "-" || !slug.ends_with('-') {
            slug.push_str(&mapped);
        }
    }
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "profil" } else { slug };
    format!("{slug}-v{number}.mobileconfig")
}

/// Meldung, wenn ein Profil mit Platzhaltern ohne Variante geladen werden soll.
pub const NEEDS_VARIANT: &str =
    "Dieses Profil gibt es nur als Variante. Bitte eine Variante wählen.";

type VersionRow = (Vec<u8>, String, String, i64, i64, Option<i64>);

/// Die fertige Datei einer Version, entschlüsselt.
pub struct VersionFile {
    pub profile_name: String,
    pub number: i64,
    pub published_at: i64,
    pub archived: bool,
    /// Name der Variante, deren Werte eingesetzt sind.
    pub variant_name: Option<String>,
    pub bytes: Vec<u8>,
}

/// Lädt eine Version eines Profils; ohne `number` die neueste. `None`, wenn es sie nicht gibt.
/// Hat das Profil Platzhalter, werden die Werte der Variante `variant` eingesetzt; ohne Variante oder mit
/// unvollständigen Werten gibt es einen Konflikt.
pub async fn version_file(
    state: &AppState,
    profile_id: i64,
    number: Option<i64>,
    variant: Option<i64>,
) -> Result<Option<VersionFile>, ApiError> {
    let row: Option<VersionRow> = sqlx::query_as(
        "SELECT v.sealed, p.uuid, p.name, v.number, v.published_at, p.archived_at
         FROM profile_versions v JOIN profiles p ON p.id = v.profile_id
         WHERE v.profile_id = ?1 AND (?2 IS NULL OR v.number = ?2)
         ORDER BY v.number DESC LIMIT 1",
    )
    .bind(profile_id)
    .bind(number)
    .fetch_optional(&state.db)
    .await?;
    let Some((sealed, uuid, profile_name, number, published_at, archived_at)) = row else {
        return Ok(None);
    };
    let mut bytes = state
        .config
        .master_key
        .open(&version_context(&uuid, number), &sealed)?;
    let has_variables = {
        let mut conn = state.db.acquire().await?;
        !variants::variables(&mut conn, profile_id).await?.is_empty()
    };
    let mut variant_name = None;
    if has_variables {
        let variant = variant.ok_or_else(|| ApiError::Conflict(NEEDS_VARIANT.into()))?;
        let (name, values) = variants::values(state, profile_id, variant).await?;
        bytes = render::substitute(&bytes, &values)?;
        variant_name = Some(name);
    }
    Ok(Some(VersionFile {
        variant_name,
        profile_name,
        number,
        published_at,
        archived: archived_at.is_some(),
        bytes,
    }))
}

impl VersionFile {
    /// Antwort, die Safari als Konfigurationsprofil erkennt. Enthält die Passwörter im Klartext.
    pub fn into_response(self) -> Response {
        (
            [
                (
                    header::CONTENT_TYPE,
                    "application/x-apple-aspen-config".to_owned(),
                ),
                (
                    header::CONTENT_DISPOSITION,
                    format!(
                        "attachment; filename=\"{}\"",
                        file_name(
                            &match &self.variant_name {
                                Some(variant_name) =>
                                    format!("{} {variant_name}", self.profile_name),
                                None => self.profile_name.clone(),
                            },
                            self.number
                        )
                    ),
                ),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ],
            self.bytes,
        )
            .into_response()
    }
}

#[derive(Debug, Deserialize)]
struct DownloadQuery {
    /// Variante, deren Werte eingesetzt werden.
    variant: Option<i64>,
}

async fn download_version(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path((id, number)): Path<(i64, i64)>,
    Query(query): Query<DownloadQuery>,
) -> Result<Response, ApiError> {
    let file = version_file(&state, id, Some(number), query.variant)
        .await?
        .ok_or(ApiError::NotFound)?;
    let text = match &file.variant_name {
        Some(variant_name) => format!("Version {number} als Variante „{variant_name}“ geladen"),
        None => format!("Version {number} als Datei geladen"),
    };
    audit::record(&state.db, &user.name, Some((id, &file.profile_name)), &text).await;
    Ok(file.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dateiname() {
        assert_eq!(
            file_name("Müllers Mail & Kalender", 3),
            "Muellers-Mail-Kalender-v3.mobileconfig"
        );
        assert_eq!(file_name("  \"; rm ", 1), "rm-v1.mobileconfig");
        assert_eq!(file_name("日本", 2), "profil-v2.mobileconfig");
    }
}
