//! Weg A, die manuelle Auslieferung: Download-Links mit Anleitungsseite und der Abruf durch Leser.
//!
//! Ein Link liefert immer die neueste veröffentlichte Version. Wer den Link hat, bekommt die Passwörter
//! im Klartext; deshalb laufen Links ab, lassen sich widerrufen und stehen nur als Hash in der Datenbank.

use std::collections::HashMap;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    AppState, audit,
    db::now,
    error::ApiError,
    payloads::FieldError,
    profiles::{self, VersionFile},
    render::german_date,
    session::{self, AdminUser, CurrentUser},
    users::{Role, User},
    variants,
};

pub fn api_routes() -> Router<AppState> {
    Router::new()
        .route("/profiles/{id}/links", get(list_links).post(create_link))
        .route("/profiles/{id}/links/{link_id}", delete(revoke_link))
        .route("/profiles/{id}/grants", get(list_grants).put(set_grants))
        .route("/users/{id}", put(update_user))
        .route("/shared", get(shared))
        .route("/shared/{id}/download", get(shared_download))
        .route("/audit", get(audit::list))
}

/// Seiten für Geräte ohne Anmeldung.
pub fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/p/{token}", get(landing))
        .route("/p/{token}/profil.mobileconfig", get(link_download))
}

async fn profile_name(state: &AppState, id: i64) -> Result<String, ApiError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT name FROM profiles WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.ok_or(ApiError::NotFound)?.0)
}

// ---------------------------------------------------------------- Links

/// Wählbare Laufzeiten in Stunden. Kurz als Voreinstellung, weil der Link die Passwörter freigibt.
const LIFETIMES: [i64; 4] = [1, 24, 24 * 7, 24 * 30];

#[derive(Debug, Serialize)]
pub struct Link {
    pub id: i64,
    pub label: String,
    pub single_use: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub use_count: i64,
    pub last_used_at: Option<i64>,
    pub last_version: Option<i64>,
    /// Die Person, deren Werte der Link ausliefert.
    pub person: Option<String>,
    /// `active`, `expired`, `revoked` oder `used`.
    pub status: &'static str,
}

type LinkRow = (
    i64,
    String,
    bool,
    i64,
    i64,
    Option<i64>,
    i64,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

const LINK_COLUMNS: &str = "id, label, single_use, created_at, expires_at, revoked_at, use_count, last_used_at, last_version,
     (SELECT name FROM variants v WHERE v.id = download_links.variant_id)";

fn link_status(
    single_use: bool,
    expires_at: i64,
    revoked_at: Option<i64>,
    use_count: i64,
) -> &'static str {
    if revoked_at.is_some() {
        "revoked"
    } else if single_use && use_count > 0 {
        "used"
    } else if expires_at <= now() {
        "expired"
    } else {
        "active"
    }
}

fn link(row: LinkRow) -> Link {
    let (
        id,
        label,
        single_use,
        created_at,
        expires_at,
        revoked_at,
        use_count,
        last_used_at,
        last_version,
        person,
    ) = row;
    Link {
        id,
        label,
        single_use,
        created_at,
        expires_at,
        use_count,
        last_used_at,
        last_version,
        person,
        status: link_status(single_use, expires_at, revoked_at, use_count),
    }
}

async fn list_links(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Link>>, ApiError> {
    profile_name(&state, id).await?;
    let rows: Vec<LinkRow> = sqlx::query_as(&format!(
        "SELECT {LINK_COLUMNS} FROM download_links WHERE profile_id = ? ORDER BY id DESC"
    ))
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.into_iter().map(link).collect()))
}

#[derive(Debug, Deserialize)]
struct LinkInput {
    #[serde(default)]
    label: String,
    hours: i64,
    #[serde(default)]
    single_use: bool,
    /// Person, deren Werte der Link ausliefert; nötig, wenn das Profil Platzhalter hat.
    #[serde(default)]
    variant_id: Option<i64>,
}

/// Legt einen Link an. Adresse und QR-Code gibt es nur in dieser Antwort; gespeichert wird der Hash.
async fn create_link(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<LinkInput>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name = profile_name(&state, id).await?;
    let label = input.label.trim().to_owned();
    let mut errors = Vec::new();
    if label.is_empty() || label.chars().count() > 100 {
        errors.push(FieldError {
            field: "label".into(),
            message:
                "Bitte angeben, für wen oder welches Gerät der Link ist (höchstens 100 Zeichen)."
                    .into(),
        });
    }
    if !LIFETIMES.contains(&input.hours) {
        errors.push(FieldError {
            field: "hours".into(),
            message: "Unbekannte Laufzeit.".into(),
        });
    }
    if !errors.is_empty() {
        return Err(ApiError::Invalid(errors));
    }
    let published: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM profile_versions WHERE profile_id = ? LIMIT 1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    if published.is_none() {
        return Err(ApiError::Conflict(
            "Das Profil hat noch keine veröffentlichte Version.".into(),
        ));
    }
    let has_variables = {
        let mut conn = state.db.acquire().await?;
        !variants::variables(&mut conn, id).await?.is_empty()
    };
    let variant_id = match (has_variables, input.variant_id) {
        (false, _) => None,
        (true, None) => {
            return Err(ApiError::Invalid(vec![FieldError {
                field: "variant_id".into(),
                message: "Bitte die Person wählen, für die der Link ist.".into(),
            }]));
        }
        (true, Some(variant)) => {
            // Prüft zugleich, dass die Person zu diesem Profil gehört und alle Werte hat.
            variants::values(&state, id, variant).await?;
            Some(variant)
        }
    };

    let token = session::random_token();
    let t = now();
    let (link_id,): (i64,) = sqlx::query_as(
        "INSERT INTO download_links (profile_id, token_hash, label, single_use, created_by, created_at, expires_at, variant_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(id)
    .bind(session::hash_token(&token))
    .bind(&label)
    .bind(input.single_use)
    .bind(user.id)
    .bind(t)
    .bind(t + input.hours * 3600)
    .bind(variant_id)
    .fetch_one(&state.db)
    .await?;
    let row: LinkRow = sqlx::query_as(&format!(
        "SELECT {LINK_COLUMNS} FROM download_links WHERE id = ?"
    ))
    .bind(link_id)
    .fetch_one(&state.db)
    .await?;

    let url = format!("{}/p/{token}", state.config.public_origin());
    let qr = qrcode::QrCode::new(url.as_bytes())
        .map_err(|e| anyhow::anyhow!("QR-Code erzeugen: {e}"))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(220, 220)
        .build();
    let text = format!(
        "Link „{label}“ angelegt, gültig bis {}{}",
        german_date(t + input.hours * 3600),
        if input.single_use { ", einmalig" } else { "" }
    );
    audit::record(&state.db, &user.name, Some((id, &name)), &text).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "link": link(row), "url": url, "qr_svg": qr })),
    ))
}

async fn revoke_link(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path((id, link_id)): Path<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    let name = profile_name(&state, id).await?;
    let row: Option<(String,)> = sqlx::query_as(
        "UPDATE download_links SET revoked_at = COALESCE(revoked_at, ?) WHERE id = ? AND profile_id = ?
         RETURNING label",
    )
    .bind(now())
    .bind(link_id)
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let (label,) = row.ok_or(ApiError::NotFound)?;
    audit::record(
        &state.db,
        &user.name,
        Some((id, &name)),
        &format!("Link „{label}“ widerrufen"),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------- Seiten für das Gerät

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Eigenständige HTML-Seite ohne Skripte, damit sie in jedem Browser und jeder Link-Vorschau gleich aussieht.
fn page(status: StatusCode, title: &str, body: &str) -> Response {
    let html = format!(
        r#"<!doctype html>
<html lang="de">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>{title}</title>
<style>
:root {{ color-scheme: light dark; font-family: system-ui, -apple-system, sans-serif; line-height: 1.5; }}
body {{ margin: 0 auto; max-width: 34rem; padding: 1.5rem 1.25rem 3rem; }}
h1 {{ font-size: 1.5rem; margin: 0 0 .25rem; }}
.muted {{ color: #6b7280; margin: 0 0 1.25rem; }}
.button {{ display: block; text-align: center; padding: .9rem 1rem; border-radius: 12px; background: #1f5fbf;
  color: #fff; font-weight: 600; text-decoration: none; margin: 1.25rem 0; }}
ol {{ padding-left: 1.25rem; }}
li {{ margin-bottom: .6rem; }}
.note {{ border: 1px solid #9ca3af66; border-radius: 12px; padding: .75rem 1rem; margin-top: 1rem; }}
.note h2 {{ font-size: 1rem; margin: 0 0 .25rem; }}
.note p {{ margin: 0; }}
</style>
</head>
<body>
{body}
</body>
</html>
"#,
        title = escape(title),
    );
    let mut response = (status, html).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'",
        ),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    response
}

fn unavailable(status: StatusCode, reason: &str) -> Response {
    page(
        status,
        "Link nicht verfügbar",
        &format!(
            "<h1>Dieser Link funktioniert nicht</h1>\n<p>{}</p>\n<p class=\"muted\">Bitte lass dir einen neuen Link geben.</p>",
            escape(reason)
        ),
    )
}

type OpenLinkRow = (i64, i64, String, bool, i64, Option<i64>, i64, Option<i64>);

struct OpenLink {
    id: i64,
    profile_id: i64,
    label: String,
    single_use: bool,
    expires_at: i64,
    file: VersionFile,
}

/// Sucht den Link zum Token und die Datei dazu. Im Fehlerfall die fertige Fehlerseite.
async fn open_link(state: &AppState, token: &str) -> Result<OpenLink, Response> {
    let internal = |e: ApiError| e.into_response();
    let row: Option<OpenLinkRow> = sqlx::query_as(
        "SELECT id, profile_id, label, single_use, expires_at, revoked_at, use_count, variant_id
         FROM download_links WHERE token_hash = ?",
    )
    .bind(session::hash_token(token))
    .fetch_optional(&state.db)
    .await
    .map_err(|e| internal(e.into()))?;
    let Some((id, profile_id, label, single_use, expires_at, revoked_at, use_count, variant_id)) =
        row
    else {
        return Err(unavailable(
            StatusCode::NOT_FOUND,
            "Die Adresse ist unbekannt oder unvollständig.",
        ));
    };
    let reason = match link_status(single_use, expires_at, revoked_at, use_count) {
        "revoked" => Some("Er wurde zurückgezogen."),
        "used" => Some("Er war nur für einen einzigen Abruf gedacht und wurde schon benutzt."),
        "expired" => Some("Er ist abgelaufen."),
        _ => None,
    };
    if let Some(reason) = reason {
        return Err(unavailable(StatusCode::GONE, reason));
    }
    let file = match profiles::version_file(state, profile_id, None, variant_id).await {
        // Platzhalter ohne Person oder ohne vollständige Werte: Die Einzelheiten gehen nur den Admin an.
        Err(ApiError::Conflict(_)) => {
            return Err(unavailable(
                StatusCode::CONFLICT,
                "Das Profil ist für diesen Link noch nicht vollständig eingerichtet.",
            ));
        }
        other => other.map_err(internal)?,
    };
    match file {
        Some(file) if !file.archived => Ok(OpenLink {
            id,
            profile_id,
            label,
            single_use,
            expires_at,
            file,
        }),
        _ => Err(unavailable(
            StatusCode::GONE,
            "Das Profil wird nicht mehr angeboten.",
        )),
    }
}

fn remaining(expires_at: i64) -> String {
    let seconds = (expires_at - now()).max(0);
    match seconds {
        s if s < 2 * 3600 => format!("noch etwa {} Minuten", (s / 60).max(1)),
        s if s < 48 * 3600 => format!("noch etwa {} Stunden", s / 3600),
        s => format!("noch etwa {} Tage", s / 86_400),
    }
}

/// Die Anleitungsseite hinter dem Link. Sie verbraucht einen einmaligen Link nicht,
/// damit eine Link-Vorschau im Messenger ihn nicht entwertet.
async fn landing(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    let link = match open_link(&state, &token).await {
        Ok(link) => link,
        Err(response) => return response,
    };
    let once = if link.single_use {
        " Er lässt sich nur ein einziges Mal benutzen."
    } else {
        ""
    };
    let body = format!(
        r#"<h1>{name}</h1>
<p class="muted">{person}Version {number} vom {date}</p>
<p>Dieses Profil richtet Konten und Einstellungen auf deinem iPhone oder iPad ein.</p>
<a class="button" href="/p/{token}/profil.mobileconfig">Profil laden</a>
<ol>
<li>Öffne diese Seite in <strong>Safari</strong>. Andere Browser können Profile nicht installieren.</li>
<li>Tippe auf „Profil laden“ und dann auf „Zulassen“.</li>
<li>Öffne die <strong>Einstellungen</strong>. Ganz oben steht „Profil geladen“. Falls nicht: Allgemein, dann „VPN und Geräteverwaltung“.</li>
<li>Tippe auf „Installieren“, gib deinen Gerätecode ein und bestätige.</li>
</ol>
<div class="note"><h2>Gut zu wissen</h2>
<p>iOS zeigt das Profil als „Nicht signiert“ an; das ist hier zu erwarten.
Ist „Schutz für gestohlene Geräte“ eingeschaltet, verlangt iOS außerhalb vertrauter Orte eine Stunde Wartezeit.
Um später zu aktualisieren, lädst du das Profil einfach erneut; es ersetzt das alte.</p></div>
<p class="muted" style="margin-top:1rem">Der Link gilt {remaining}.{once}</p>"#,
        name = escape(&link.file.profile_name),
        person = match &link.file.person {
            Some(person) => format!("Für {} · ", escape(person)),
            None => String::new(),
        },
        number = link.file.number,
        date = german_date(link.file.published_at),
        token = escape(&token),
        remaining = remaining(link.expires_at),
    );
    page(StatusCode::OK, &link.file.profile_name, &body)
}

/// Liefert die Datei und zählt den Abruf. Bei einem einmaligen Link gewinnt genau ein Abruf.
async fn link_download(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    let link = match open_link(&state, &token).await {
        Ok(link) => link,
        Err(response) => return response,
    };
    let t = now();
    let counted = sqlx::query(
        "UPDATE download_links SET use_count = use_count + 1, last_used_at = ?, last_version = ?
         WHERE id = ? AND revoked_at IS NULL AND expires_at > ? AND (single_use = 0 OR use_count = 0)",
    )
    .bind(t)
    .bind(link.file.number)
    .bind(link.id)
    .bind(t)
    .execute(&state.db)
    .await;
    match counted {
        Err(e) => return ApiError::from(e).into_response(),
        Ok(done) if done.rows_affected() == 0 => {
            return unavailable(
                StatusCode::GONE,
                "Er wurde gerade eben schon benutzt oder ist abgelaufen.",
            );
        }
        Ok(_) => {}
    }
    let text = format!(
        "Version {} über Link „{}“ geladen",
        link.file.number, link.label
    );
    audit::record(
        &state.db,
        "Gerät (Link)",
        Some((link.profile_id, &link.file.profile_name)),
        &text,
    )
    .await;
    link.file.into_response()
}

// ---------------------------------------------------------------- Leser

/// Darf dieser Nutzer das Profil sehen und laden?
async fn may_read(state: &AppState, user: &User, profile_id: i64) -> Result<bool, ApiError> {
    if user.role == Role::Admin || user.all_profiles {
        return Ok(true);
    }
    let row: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM profile_grants WHERE profile_id = ? AND user_id = ?")
            .bind(profile_id)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    Ok(row.is_some())
}

#[derive(Debug, Serialize)]
struct SharedProfile {
    id: i64,
    name: String,
    description: String,
    version: i64,
    published_at: i64,
    /// Falsch, wenn das Profil je Person ausgeliefert wird und diesem Nutzer keine Person zugeordnet ist.
    loadable: bool,
}

/// Die Profile, die der angemeldete Nutzer laden darf: veröffentlicht, nicht archiviert, für ihn freigegeben.
async fn shared(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<SharedProfile>>, ApiError> {
    let everything = user.role == Role::Admin || user.all_profiles;
    type Row = (i64, String, String, i64, i64, bool, Option<i64>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.id, p.name, p.description, v.number, v.published_at, p.variables != '[]',
                (SELECT g.variant_id FROM profile_grants g WHERE g.profile_id = p.id AND g.user_id = ?2)
         FROM profiles p JOIN profile_versions v ON v.profile_id = p.id
         WHERE p.archived_at IS NULL
           AND v.number = (SELECT MAX(number) FROM profile_versions WHERE profile_id = p.id)
           AND (?1 OR EXISTS (SELECT 1 FROM profile_grants g WHERE g.profile_id = p.id AND g.user_id = ?2))
         ORDER BY p.name COLLATE NOCASE, p.id",
    )
    .bind(everything)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(id, name, description, version, published_at, per_person, variant)| {
                    SharedProfile {
                        id,
                        name,
                        description,
                        version,
                        published_at,
                        loadable: !per_person || variant.is_some(),
                    }
                },
            )
            .collect(),
    ))
}

async fn shared_download(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    // Nicht freigegeben sieht aus wie nicht vorhanden, damit sich nichts erraten lässt.
    if !may_read(&state, &user, id).await? {
        return Err(ApiError::NotFound);
    }
    let variant: Option<(Option<i64>,)> = sqlx::query_as(
        "SELECT variant_id FROM profile_grants WHERE profile_id = ? AND user_id = ?",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    let file = profiles::version_file(&state, id, None, variant.and_then(|(v,)| v))
        .await?
        .filter(|f| !f.archived)
        .ok_or(ApiError::NotFound)?;
    let text = format!("Version {} nach Anmeldung geladen", file.number);
    audit::record(&state.db, &user.name, Some((id, &file.profile_name)), &text).await;
    Ok(file.into_response())
}

// ---------------------------------------------------------------- Freigaben

#[derive(Debug, Serialize)]
struct Grant {
    user_id: i64,
    name: String,
    email: Option<String>,
    /// Einzeln für dieses Profil freigegeben.
    granted: bool,
    /// Sieht ohnehin alle Profile.
    all_profiles: bool,
    /// Person, deren Werte dieser Leser bekommt, wenn das Profil Platzhalter hat.
    variant_id: Option<i64>,
}

async fn read_grants(state: &AppState, id: i64) -> Result<Vec<Grant>, ApiError> {
    type Row = (i64, String, Option<String>, bool, bool, Option<i64>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT u.id, u.name, u.email,
                EXISTS (SELECT 1 FROM profile_grants g WHERE g.profile_id = ?1 AND g.user_id = u.id),
                u.all_profiles,
                (SELECT g.variant_id FROM profile_grants g WHERE g.profile_id = ?1 AND g.user_id = u.id)
         FROM users u WHERE u.role = 'reader' ORDER BY u.name COLLATE NOCASE, u.id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(user_id, name, email, granted, all_profiles, variant_id)| Grant {
                user_id,
                name,
                email,
                granted,
                all_profiles,
                variant_id,
            },
        )
        .collect())
}

async fn list_grants(
    _: AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Grant>>, ApiError> {
    profile_name(&state, id).await?;
    Ok(Json(read_grants(&state, id).await?))
}

#[derive(Debug, Deserialize)]
struct GrantsInput {
    user_ids: Vec<i64>,
    /// Je Leser die Person, deren Werte er bekommt (nur bei Profilen mit Platzhaltern).
    #[serde(default)]
    variants: HashMap<i64, i64>,
}

/// Setzt die einzeln freigegebenen Leser dieses Profils auf genau die genannten.
async fn set_grants(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<GrantsInput>,
) -> Result<Json<Vec<Grant>>, ApiError> {
    let name = profile_name(&state, id).await?;
    let before = read_grants(&state, id).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM profile_grants WHERE profile_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for user_id in &input.user_ids {
        // Nur Leser, die es gibt; alles andere wird still übergangen.
        sqlx::query(
            "INSERT OR IGNORE INTO profile_grants (profile_id, user_id, variant_id)
             SELECT ?1, id, (SELECT v.id FROM variants v WHERE v.id = ?3 AND v.profile_id = ?1)
             FROM users WHERE id = ?2 AND role = 'reader'",
        )
        .bind(id)
        .bind(user_id)
        .bind(input.variants.get(user_id))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    let after = read_grants(&state, id).await?;
    for (old, new) in before.iter().zip(&after) {
        if old.granted == new.granted && new.granted && old.variant_id != new.variant_id {
            let text = format!("Zuordnung der Person für {} geändert", new.name);
            audit::record(&state.db, &user.name, Some((id, &name)), &text).await;
        }
        if old.granted != new.granted {
            let text = match new.granted {
                true => format!("Für {} freigegeben", new.name),
                false => format!("Freigabe für {} entzogen", new.name),
            };
            audit::record(&state.db, &user.name, Some((id, &name)), &text).await;
        }
    }
    Ok(Json(after))
}

#[derive(Debug, Deserialize)]
struct UserInput {
    all_profiles: bool,
}

async fn update_user(
    AdminUser(admin): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<UserInput>,
) -> Result<StatusCode, ApiError> {
    let row: Option<(String,)> =
        sqlx::query_as("UPDATE users SET all_profiles = ? WHERE id = ? RETURNING name")
            .bind(input.all_profiles)
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (name,) = row.ok_or(ApiError::NotFound)?;
    let text = match input.all_profiles {
        true => format!("{name} darf alle Profile sehen"),
        false => format!("{name} sieht nur noch einzeln freigegebene Profile"),
    };
    audit::record(&state.db, &admin.name, None, &text).await;
    Ok(StatusCode::NO_CONTENT)
}
