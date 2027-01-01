//! Profiles, their drafts and published versions: storage and API.

use std::collections::{HashMap, HashSet};

use anyhow::Context;
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    AppState, audit,
    crypto::{MasterKey, new_uuid},
    db::now,
    error::ApiError,
    i18n::{t, tf},
    payloads::{self, FieldError, Kind},
    render::{self, PayloadData, SecretMap, Secrets, Snapshot, Stamp},
    session::CurrentUser,
    variants::{self, Variable, VariantOut},
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(kinds))
        .routes(routes!(list, create))
        .routes(routes!(detail, update, delete))
        .routes(routes!(archive))
        .routes(routes!(duplicate))
        .routes(routes!(add_payload))
        .routes(routes!(update_payload, delete_payload))
        .routes(routes!(preview_draft))
        .routes(routes!(publish))
        .routes(routes!(preview_version))
        .routes(routes!(download_version))
}

// ---------------------------------------------------------------- Output

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ProfileSummary {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub organization: String,
    /// Day (YYYY-MM-DD) on which the device removes the profile by itself.
    pub removal_date: Option<String>,
    /// Text the device shows before installing.
    pub consent_text: String,
    pub identifier: String,
    /// The draft differs from the last published state.
    pub draft_dirty: bool,
    pub archived: bool,
    pub updated_at: i64,
    pub payload_count: i64,
    pub latest_version: Option<i64>,
    pub published_at: Option<i64>,
    /// Kinds of the payloads of the draft, in their order.
    pub kinds: Vec<String>,
    pub variant_count: i64,
    /// Links that still deliver: not revoked, not expired, not used up.
    pub link_count: i64,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PayloadOut {
    pub id: i64,
    /// References from other payloads point here, for example a VPN to its certificate.
    pub uuid: String,
    pub kind: String,
    pub title: String,
    #[schema(value_type = Object)]
    pub fields: Map<String, Value>,
    /// Names of the secrets that are set. The values leave the service only inside the finished profile.
    pub secrets: Vec<String>,
    /// Placeholders this payload uses, also those inside its secrets.
    pub placeholders: Vec<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct VersionOut {
    pub number: i64,
    pub note: String,
    pub published_at: i64,
    pub published_by: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ProfileDetail {
    #[serde(flatten)]
    pub summary: ProfileSummary,
    pub payloads: Vec<PayloadOut>,
    pub versions: Vec<VersionOut>,
    /// Placeholders of the profile; with them the profile comes in variants.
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
    Option<String>,
    i64,
    i64,
);

// Goes into SQL through AssertSqlSafe: a constant, never input.
const SUMMARY_SQL: &str =
    "SELECT p.id, p.name, p.description, p.organization, p.identifier, p.draft_dirty,
            p.archived_at, p.updated_at,
            (SELECT COUNT(*) FROM payloads x WHERE x.profile_id = p.id),
            (SELECT MAX(number) FROM profile_versions v WHERE v.profile_id = p.id),
            (SELECT MAX(published_at) FROM profile_versions v WHERE v.profile_id = p.id),
            p.removal_date, p.consent_text,
            (SELECT group_concat(kind) FROM
                (SELECT kind FROM payloads x WHERE x.profile_id = p.id ORDER BY position, id)),
            (SELECT COUNT(*) FROM variants a WHERE a.profile_id = p.id),
            (SELECT COUNT(*) FROM download_links l
              WHERE l.profile_id = p.id AND l.revoked_at IS NULL
                AND l.expires_at > CAST(strftime('%s', 'now') AS INTEGER)
                AND NOT (l.single_use AND l.use_count > 0))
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
        kinds: row
            .13
            .map(|kinds| kinds.split(',').map(str::to_owned).collect())
            .unwrap_or_default(),
        variant_count: row.14,
        link_count: row.15,
    }
}

// ---------------------------------------------------------------- Storage

/// Name, description, organization, identifier, UUID, removal date, consent text.
type DraftRow = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    String,
);

/// The draft of a profile: its state without secrets, plus the row IDs of the payloads in the same order.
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
            fields: serde_json::from_str(&fields).context("reading the stored fields")?,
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

/// Decrypts all secrets of the draft.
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
        let text = String::from_utf8(plain).context("secret is not text")?;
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

pub(crate) async fn read_detail(state: &AppState, id: i64) -> Result<ProfileDetail, ApiError> {
    let mut conn = state.db.acquire().await?;
    let row: Option<SummaryRow> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{SUMMARY_SQL} WHERE p.id = ?")))
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
    let summary = summary(row.ok_or(ApiError::NotFound)?);
    let (draft, ids) = load_draft(&mut conn, id).await?;
    let secrets = load_secrets(&mut conn, &state.config.master_key, id).await?;
    let payloads = draft
        .payloads
        .into_iter()
        .zip(ids)
        .map(|(p, id)| PayloadOut {
            id,
            placeholders: used_placeholders(&p, &secrets),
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

// ---------------------------------------------------------------- Profiles

/// The field reference: every payload kind conf:etti has a form for.
///
/// Per field it gives the key, the input type with its options or limits, whether it is required, its default
/// and the condition under which it applies (`show_if`). This is what `fields` and `secrets` of a payload may
/// contain; it comes from the same definitions that validate the input. Labels are in the language of the
/// instance, keys and values are not.
#[utoipa::path(get, path = "/payload-kinds", tag = "Payloads", responses(
    (status = 200, description = "Every kind with its fields", body = [Kind])
))]
async fn kinds(_: CurrentUser) -> Json<&'static [Kind]> {
    Json(payloads::kinds())
}

/// All profiles, as summaries.
#[utoipa::path(get, path = "/profiles", tag = "Profiles", responses(
    (status = 200, description = "All profiles, newest change first", body = [ProfileSummary])
))]
async fn list(
    _: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<ProfileSummary>>, ApiError> {
    let rows: Vec<SummaryRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SUMMARY_SQL} ORDER BY p.name COLLATE NOCASE, p.id"
    )))
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.into_iter().map(summary).collect()))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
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
        let at_most = |max: usize| tf("At most {max} characters.", &[("max", &max)]);
        let mut errors = Vec::new();
        let mut problem = |field: &str, message: &str| {
            errors.push(FieldError {
                field: field.into(),
                message: message.into(),
            })
        };
        if clean.name.is_empty() {
            problem("name", t("Required field."));
        } else if clean.name.chars().count() > 100 {
            problem("name", &at_most(100));
        }
        if clean.description.chars().count() > 1000 {
            problem("description", &at_most(1000));
        }
        if clean.organization.chars().count() > 100 {
            problem("organization", &at_most(100));
        }
        if clean.consent_text.chars().count() > 2000 {
            problem("consent_text", &at_most(2000));
        }
        if let Some(date) = &clean.removal_date {
            match render::day_to_unix(date) {
                None => problem(
                    "removal_date",
                    t("Expected a date in the format YYYY-MM-DD."),
                ),
                Some(day) if day <= now() => {
                    problem("removal_date", t("The date must be in the future."))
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

/// Identifier from the reversed host name of the portal, for example `org.example.confetti.<uuid>`.
fn new_identifier(state: &AppState, uuid: &str) -> String {
    let prefix = match state.config.public_url.host() {
        Some(url::Host::Domain(domain)) if domain.contains('.') => {
            domain.split('.').rev().collect::<Vec<_>>().join(".")
        }
        _ => "confetti".to_owned(),
    };
    format!("{prefix}.{}", uuid.to_lowercase())
}

pub(crate) async fn insert_profile(
    conn: &mut SqliteConnection,
    state: &AppState,
    input: &ProfileInput,
) -> Result<(i64, String), ApiError> {
    let uuid = new_uuid();
    let created = now();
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
    .bind(created)
    .bind(created)
    .fetch_one(&mut *conn)
    .await?;
    Ok((id, uuid))
}

/// Creates a profile with an empty draft.
#[utoipa::path(post, path = "/profiles", tag = "Profiles", request_body = ProfileInput, responses(
    (status = 201, description = "The new profile", body = ProfileDetail)
))]
async fn create(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Json(input): Json<ProfileInput>,
) -> Result<(StatusCode, Json<ProfileDetail>), ApiError> {
    let input = input.checked()?;
    let mut conn = state.db.acquire().await?;
    let (id, _) = insert_profile(&mut conn, &state, &input).await?;
    drop(conn);
    audit::record(&user.name, Some((id, &input.name)), t("Profile created"));
    Ok((StatusCode::CREATED, Json(read_detail(&state, id).await?)))
}

/// The profile: general settings, draft payloads, placeholders, variants and versions.
#[utoipa::path(get, path = "/profiles/{id}", tag = "Profiles", params(("id" = i64, Path, description = "Profile")), responses(
    (status = 200, description = "The profile", body = ProfileDetail)
))]
async fn detail(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ProfileDetail>, ApiError> {
    Ok(Json(read_detail(&state, id).await?))
}

/// Changes the general settings. They belong to the draft and reach devices with the next version.
#[utoipa::path(put, path = "/profiles/{id}", tag = "Profiles", params(("id" = i64, Path, description = "Profile")), request_body = ProfileInput, responses(
    (status = 200, description = "The whole profile after the change", body = ProfileDetail)
))]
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
        &user.name,
        Some((id, &input.name)),
        t("General settings changed"),
    );
    Ok(Json(read_detail(&state, id).await?))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ArchiveInput {
    archived: bool,
}

/// Archives a profile or takes it back. While a profile is archived, its links deliver nothing.
#[utoipa::path(post, path = "/profiles/{id}/archive", tag = "Profiles", params(("id" = i64, Path, description = "Profile")), request_body = ArchiveInput, responses(
    (status = 200, description = "The whole profile after the change", body = ProfileDetail)
))]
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
    let detail = read_detail(&state, id).await?;
    let text = if input.archived {
        t("Profile archived")
    } else {
        t("Profile restored")
    };
    audit::record(&user.name, Some((id, &detail.summary.name)), text);
    Ok(Json(detail))
}

/// Deleting works only as long as nothing has been published. After that a device may carry the profile;
/// it is then archived instead of deleted.
#[utoipa::path(delete, path = "/profiles/{id}", tag = "Profiles", params(("id" = i64, Path, description = "Profile")), responses(
    (status = 204, description = "Deleted"),
    (status = 409, description = "A version has been published; archive the profile instead", body = crate::error::ErrorBody)
))]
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
            t("The profile has already been published. It can be archived, but not deleted.")
                .to_owned(),
        ));
    }
    let deleted: Option<(String,)> =
        sqlx::query_as("DELETE FROM profiles WHERE id = ? RETURNING name")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let (name,) = deleted.ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    // Without a profile ID: the row is gone, the name stays readable in the entry.
    audit::record(
        &user.name,
        None,
        &tf("Profile “{name}” deleted", &[("name", &name)]),
    );
    Ok(StatusCode::NO_CONTENT)
}

/// Copies the draft into a new profile with its own identifier and its own UUIDs,
/// so that both can sit side by side on one device.
#[utoipa::path(post, path = "/profiles/{id}/duplicate", tag = "Profiles", params(("id" = i64, Path, description = "Profile")), responses(
    (status = 201, description = "The copy", body = ProfileDetail)
))]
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
        name: tf("Copy of {name}", &[("name", &draft.name)])
            .chars()
            .take(100)
            .collect(),
        description: draft.description.clone(),
        organization: draft.organization.clone(),
        removal_date: draft.removal_date.clone(),
        consent_text: draft.consent_text.clone(),
    };
    let (new_id, _) = insert_profile(&mut tx, &state, &input).await?;
    // Placeholders are part of the profile's structure and come along; the variants and their values do not.
    sqlx::query("UPDATE profiles SET variables = (SELECT variables FROM profiles WHERE id = ?) WHERE id = ?")
        .bind(id)
        .bind(new_id)
        .execute(&mut *tx)
        .await?;
    // The copy gets its own UUIDs; references between the payloads follow.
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
        &user.name,
        Some((new_id, &input.name)),
        &tf("Created as a copy of “{name}”", &[("name", &draft.name)]),
    );
    Ok((
        StatusCode::CREATED,
        Json(read_detail(&state, new_id).await?),
    ))
}

// ---------------------------------------------------------------- Payloads

/// UUID and kind of the other payloads of a profile; references may point to these.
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

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct PayloadInput {
    /// Only when creating; the kind of a payload does not change afterwards.
    #[serde(default)]
    kind: String,
    #[serde(default)]
    #[schema(value_type = Object)]
    fields: Map<String, Value>,
    #[serde(default)]
    #[schema(value_type = Object)]
    secrets: Map<String, Value>,
}

/// Adds a payload to the draft.
///
/// `fields` and `secrets` follow the kind as `GET /api/payload-kinds` describes it: fields of input type
/// `secret`, and files marked secret, go into `secrets`, everything else into `fields`. Text and secret fields
/// may contain placeholders, written `{{key}}`. The kind `raw` takes any payload without a form: its name in
/// `fields.name` and the XML `<dict>` of the payload in `secrets.xml`.
#[utoipa::path(post, path = "/profiles/{id}/payloads", tag = "Payloads", params(("id" = i64, Path, description = "Profile")), request_body = PayloadInput, responses(
    (status = 201, description = "The whole profile after the change", body = ProfileDetail)
))]
async fn add_payload(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<PayloadInput>,
) -> Result<(StatusCode, Json<ProfileDetail>), ApiError> {
    let kind = payloads::kind(&input.kind)
        .ok_or_else(|| ApiError::BadRequest(t("Unknown kind.").to_owned()))?;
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
    let detail = read_detail(&state, id).await?;
    let text = tf(
        "Payload added: {title}",
        &[("title", &kind.title(&checked.fields))],
    );
    audit::record(&user.name, Some((id, &detail.summary.name)), &text);
    Ok((StatusCode::CREATED, Json(detail)))
}

/// Replaces the fields of a payload.
///
/// In `secrets`, a value sets it, `null` deletes it, and an absent key keeps what is stored. `kind` is ignored.
#[utoipa::path(put, path = "/profiles/{id}/payloads/{payload_id}", tag = "Payloads", params(("id" = i64, Path, description = "Profile"), ("payload_id" = i64, Path, description = "Payload of the draft")), request_body = PayloadInput, responses(
    (status = 200, description = "The whole profile after the change", body = ProfileDetail)
))]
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
    let kind = payloads::kind(&kind).context("stored kind is unknown")?;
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
    let detail = read_detail(&state, id).await?;
    // Whether a password was set or removed is in the entry; the value never is.
    let template = match (checked.set.is_empty(), checked.clear.is_empty()) {
        (true, true) => "Payload changed: {title}",
        (false, _) => "Payload changed: {title} (password or secret file set anew)",
        (true, false) => "Payload changed: {title} (password removed)",
    };
    let text = tf(template, &[("title", &kind.title(&checked.fields))]);
    audit::record(&user.name, Some((id, &detail.summary.name)), &text);
    Ok(Json(detail))
}

/// Removes a payload from the draft.
#[utoipa::path(delete, path = "/profiles/{id}/payloads/{payload_id}", tag = "Payloads", params(("id" = i64, Path, description = "Profile"), ("payload_id" = i64, Path, description = "Payload of the draft")), responses(
    (status = 200, description = "The whole profile after the change", body = ProfileDetail)
))]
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
    let detail = read_detail(&state, id).await?;
    let title = match (
        payloads::kind(&kind),
        serde_json::from_str::<Map<String, Value>>(&fields),
    ) {
        (Some(k), Ok(f)) => k.title(&f),
        _ => kind,
    };
    let text = tf("Payload removed: {title}", &[("title", &title)]);
    audit::record(&user.name, Some((id, &detail.summary.name)), &text);
    Ok(Json(detail))
}

// ---------------------------------------------------------------- Versions

/// A profile as text, for reading. Secrets are blacked out.
#[derive(Debug, Serialize, utoipa::ToSchema)]
struct Preview {
    xml: String,
}

fn xml_response(bytes: Vec<u8>) -> Result<Json<Preview>, ApiError> {
    let xml = String::from_utf8(bytes).context("profile is not UTF-8")?;
    Ok(Json(Preview { xml }))
}

/// The placeholders a payload uses in its fields and secrets, each once, in order of appearance.
fn used_placeholders(payload: &PayloadData, secrets: &SecretMap) -> Vec<String> {
    fn texts<'a>(value: &'a Value, out: &mut Vec<&'a str>) {
        match value {
            Value::String(s) => out.push(s),
            Value::Array(items) => items.iter().for_each(|v| texts(v, out)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    // Files (objects with name and content) are left out.
    payload.fields.values().for_each(|v| texts(v, &mut all));
    if let Some(own) = secrets.get(&payload.uuid) {
        all.extend(own.values().map(String::as_str));
    }
    let mut found: Vec<String> = Vec::new();
    for key in all.into_iter().flat_map(payloads::placeholders) {
        if !found.iter().any(|k| k == key) {
            found.push(key.to_owned());
        }
    }
    found
}

/// A placeholder that occurs in the payloads but is not defined.
fn unknown_placeholder(
    draft: &Snapshot,
    secrets: &SecretMap,
    known: &[Variable],
) -> Option<String> {
    draft
        .payloads
        .iter()
        .flat_map(|payload| used_placeholders(payload, secrets))
        .find(|key| !known.iter().any(|v| v.key == *key))
}

/// Records a fingerprint for each secret so that versions can be compared.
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

/// The draft as a profile, with redacted passwords.
#[utoipa::path(get, path = "/profiles/{id}/preview", tag = "Payloads", params(("id" = i64, Path, description = "Profile")), responses(
    (status = 200, description = "The profile as XML", body = Preview)
))]
async fn preview_draft(
    _: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Preview>, ApiError> {
    let mut conn = state.db.acquire().await?;
    let (draft, _) = load_draft(&mut conn, id).await?;
    xml_response(render::render(&draft, Secrets::Redacted, None)?)
}

#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
struct PublishInput {
    #[serde(default)]
    note: String,
}

/// Turns the draft into the next, immutable version.
#[utoipa::path(post, path = "/profiles/{id}/publish", tag = "Versions", params(("id" = i64, Path, description = "Profile")), request_body = PublishInput, responses(
    (status = 201, description = "The profile with its new version", body = ProfileDetail),
    (status = 409, description = "The draft cannot be published: it is empty, unchanged or incomplete; `message` says which", body = crate::error::ErrorBody)
))]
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
            t("The profile has no payloads yet.").to_owned(),
        ));
    }
    if let (false, Some(latest)) = (dirty, latest) {
        return Err(ApiError::Conflict(tf(
            "Nothing has changed since version {latest}.",
            &[("latest", &latest)],
        )));
    }
    // The rules may have become stricter since saving; only what is valid today gets published.
    if draft
        .removal_date
        .as_deref()
        .and_then(render::day_to_unix)
        .is_some_and(|day| day <= now())
    {
        return Err(ApiError::Conflict(
            t("The removal date is in the past. Please change it under “General”.").to_owned(),
        ));
    }
    let all: Vec<(String, String)> = draft
        .payloads
        .iter()
        .map(|p| (p.uuid.clone(), p.kind.clone()))
        .collect();
    for payload in &draft.payloads {
        let kind = payloads::kind(&payload.kind).context("stored kind is unknown")?;
        let stored: HashSet<String> = payload.secrets.iter().cloned().collect();
        if payloads::check(kind, &payload.fields, &Map::new(), &stored, &all).is_err() {
            return Err(ApiError::Conflict(tf(
                "“{title}” is incomplete. Please open and save it.",
                &[("title", &kind.title(&payload.fields))],
            )));
        }
    }

    let secrets = load_secrets(&mut tx, key, id).await?;
    let known = variants::variables(&mut tx, id).await?;
    if let Some(unknown) = unknown_placeholder(&draft, &secrets, &known) {
        // The braces are part of the value: `tf` has no way to escape them in a template.
        return Err(ApiError::Conflict(tf(
            "The placeholder {placeholder} is not defined. Please define it under “Variants” or remove it from the payload.",
            &[("placeholder", &format!("{{{{{unknown}}}}}"))],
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
    .bind(serde_json::to_string(&draft).context("storing the state")?)
    .bind(key.seal(&version_context(&draft.uuid, stamp.number), &profile)?)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE profiles SET draft_dirty = 0 WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let text = match note.is_empty() {
        true => tf("Version {number} published", &[("number", &stamp.number)]),
        false => tf(
            "Version {number} published: {note}",
            &[("number", &stamp.number), ("note", &note)],
        ),
    };
    audit::record(&user.name, Some((id, &draft.name)), &text);
    Ok((StatusCode::CREATED, Json(read_detail(&state, id).await?)))
}

/// A published version as a profile, with redacted passwords.
#[utoipa::path(get, path = "/profiles/{id}/versions/{number}/preview", tag = "Versions", params(("id" = i64, Path, description = "Profile"), ("number" = i64, Path, description = "Version number, counted from 1")), responses(
    (status = 200, description = "The profile as XML", body = Preview)
))]
async fn preview_version(
    _: CurrentUser,
    State(state): State<AppState>,
    Path((id, number)): Path<(i64, i64)>,
) -> Result<Json<Preview>, ApiError> {
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT snapshot, published_at FROM profile_versions WHERE profile_id = ? AND number = ?",
    )
    .bind(id)
    .bind(number)
    .fetch_optional(&state.db)
    .await?;
    let (snapshot, published_at) = row.ok_or(ApiError::NotFound)?;
    let snapshot: Snapshot = serde_json::from_str(&snapshot).context("reading the stored state")?;
    xml_response(render::render(
        &snapshot,
        Secrets::Redacted,
        Some(Stamp {
            number,
            published_at,
        }),
    )?)
}

/// File name from the profile name, using only characters that work in every header and file system.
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
    let slug = if slug.is_empty() { t("profile") } else { slug };
    format!("{slug}-v{number}.mobileconfig")
}

/// Message when a profile with placeholders is requested without a variant. English; pass it through `t`.
pub const NEEDS_VARIANT: &str = "This profile only exists as a variant. Please choose a variant.";

type VersionRow = (Vec<u8>, String, String, i64, i64, Option<i64>);

/// The finished file of a version, decrypted.
pub struct VersionFile {
    pub profile_name: String,
    pub number: i64,
    pub published_at: i64,
    pub archived: bool,
    /// Name of the variant whose values are filled in.
    pub variant_name: Option<String>,
    pub bytes: Vec<u8>,
}

/// Loads a version of a profile; without `number` the latest. `None` if there is none.
/// If the profile has placeholders, the values of the variant `variant` are filled in; without a variant or
/// with incomplete values the result is a conflict.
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
        let variant = variant.ok_or_else(|| ApiError::Conflict(t(NEEDS_VARIANT).to_owned()))?;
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
    /// Response that Safari recognises as a configuration profile. Contains the passwords in plain text.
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

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct DownloadQuery {
    /// Variant whose values are filled in.
    variant: Option<i64>,
}

/// The real `.mobileconfig` of a version, **with passwords in clear text**.
#[utoipa::path(get, path = "/profiles/{id}/versions/{number}/download", tag = "Versions", params(("id" = i64, Path, description = "Profile"), ("number" = i64, Path, description = "Version number, counted from 1"), DownloadQuery), responses(
    (status = 200, description = "The `.mobileconfig` file", body = String, content_type = "application/x-apple-aspen-config"),
    (status = 409, description = "The profile has placeholders and `variant` is missing or lacks values", body = crate::error::ErrorBody)
))]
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
        Some(variant_name) => tf(
            "Version {number} downloaded as variant “{variant}”",
            &[("number", &number), ("variant", variant_name)],
        ),
        None => tf(
            "Version {number} downloaded as a file",
            &[("number", &number)],
        ),
    };
    audit::record(&user.name, Some((id, &file.profile_name)), &text);
    Ok(file.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(
            file_name("Müllers Mail & Kalender", 3),
            "Muellers-Mail-Kalender-v3.mobileconfig"
        );
        assert_eq!(file_name("  \"; rm ", 1), "rm-v1.mobileconfig");
        assert_eq!(file_name("日本", 2), "profile-v2.mobileconfig");
    }
}
