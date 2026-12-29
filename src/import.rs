//! Import vorhandener `.mobileconfig`-Dateien.
//!
//! Jeder Payload wird, wenn möglich, zu einem Formular-Inhalt. Maßgeblich ist die Gegenprobe: Erzeugt
//! Mopo aus dem übernommenen Inhalt nicht wieder alle Schlüssel des Originals mit denselben Werten,
//! bleibt der Payload unverändert als roher Inhalt erhalten. So geht beim Import nichts verloren.

use std::collections::{HashMap, HashSet};

use anyhow::Context;
use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use base64::{Engine, engine::general_purpose::STANDARD};
use plist::{Dictionary, Value as Plist};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    AppState, audit,
    crypto::new_uuid,
    error::ApiError,
    payloads::{self, Encode, Field, FieldError, Input, Kind},
    profiles::{self, ProfileInput},
    render::{self, PayloadData, SecretMap, Secrets, Snapshot},
    session::CurrentUser,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/profiles/import", post(import))
}

/// Schlüssel, die jeder Payload trägt und die Mopo selbst setzt.
const META: &[&str] = &[
    "PayloadType",
    "PayloadVersion",
    "PayloadIdentifier",
    "PayloadUUID",
    "PayloadDisplayName",
    "PayloadDescription",
    "PayloadOrganization",
    "PayloadCertificateFileName",
];

/// Schlüssel, die Mopo aus anderen Angaben ableitet und die im Original fehlen dürfen.
const DERIVED: &[&str] = &["SubCalAccountUseSSL"];

/// Was Apple annimmt, wenn ein Ja/Nein-Schlüssel fehlt, sofern es „Ja“ ist. Alle anderen gelten als „Nein“.
/// Quelle: `default` im Schema `apple/device-management`, Stand Dezember 2026.
fn absent_means_true(kind: &Kind, field: &Field) -> bool {
    let key = field.plist.unwrap_or("");
    kind.id == "restrictions" && (key.starts_with("allow") || key.starts_with("safariAllow"))
        || matches!(
            key,
            "AutoJoin"
                | "LDAPAccountUseSSL"
                | "CalDAVUseSSL"
                | "CardDAVUseSSL"
                | "IsRemovable"
                | "allowSimple"
                | "EnableMail"
                | "EnableContacts"
                | "EnableCalendars"
                | "EnableReminders"
                | "EnableNotes"
        )
}

fn file_bytes(data: &[u8]) -> Result<Dictionary, String> {
    // Ein signiertes Profil ist ein CMS-Umschlag; das eigentliche Profil steht als Klartext darin.
    let start = data
        .windows(5)
        .position(|w| w == b"<?xml")
        .or_else(|| data.windows(6).position(|w| w == b"<plist"));
    let end = data.windows(8).rposition(|w| w == b"</plist>");
    let xml = match (start, end) {
        (Some(start), Some(end)) if start < end => &data[start..end + 8],
        _ => return Err("Die Datei enthält kein Profil im XML-Format.".into()),
    };
    let root = Plist::from_reader_xml(xml)
        .map_err(|e| format!("Die Datei ist kein gültiges Profil: {e}"))?
        .into_dictionary()
        .ok_or("Die Datei ist kein gültiges Profil.")?;
    if root.contains_key("EncryptedPayloadContent") {
        return Err("Verschlüsselte Profile lassen sich nicht importieren.".into());
    }
    if root.get("PayloadType").and_then(Plist::as_string) != Some("Configuration") {
        return Err(
            "Die Datei ist kein Konfigurationsprofil (PayloadType ist nicht „Configuration“)."
                .into(),
        );
    }
    Ok(root)
}

fn get<'a>(dict: &'a Dictionary, path: &str) -> Option<&'a Plist> {
    let mut parts = path.split('.');
    let mut current = dict.get(parts.next()?)?;
    for part in parts {
        current = match (part, current) {
            ("0", Plist::Array(items)) => items.first()?,
            (key, Plist::Dictionary(d)) => d.get(key)?,
            _ => return None,
        };
    }
    Some(current)
}

/// Alle Blätter eines Payloads als Pfad → Wert. Listen aus einfachen Werten zählen als ein Blatt.
fn leaves(value: &Plist, path: String, out: &mut HashMap<String, Plist>) {
    match value {
        Plist::Dictionary(dict) => {
            for (key, inner) in dict {
                let next = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                leaves(inner, next, out);
            }
        }
        Plist::Array(items)
            if items
                .iter()
                .any(|i| matches!(i, Plist::Dictionary(_) | Plist::Array(_))) =>
        {
            for (i, inner) in items.iter().enumerate() {
                leaves(inner, format!("{path}.{i}"), out);
            }
        }
        other => {
            out.insert(path, other.clone());
        }
    }
}

fn kind_for(dict: &Dictionary) -> Option<&'static Kind> {
    let payload_type = dict.get("PayloadType")?.as_string()?;
    let text = |key: &str| dict.get(key).and_then(Plist::as_string);
    let id = match payload_type {
        "com.apple.vpn.managed" => match (text("VPNType"), text("VPNSubType")) {
            (Some("IKEv2"), _) => "vpn_ikev2",
            (Some("IPSec"), _) => "vpn_ipsec",
            (Some("L2TP"), _) => "vpn_l2tp",
            (Some("VPN"), Some("com.wireguard.ios")) => "wireguard",
            _ => return None,
        },
        "com.apple.wifi.managed" => match dict.contains_key("EAPClientConfiguration") {
            true => "wifi_enterprise",
            false => "wifi",
        },
        "com.apple.security.root" | "com.apple.security.pkcs1" => "certificate",
        other => {
            return payloads::kinds()
                .iter()
                .find(|k| k.id != "raw" && k.payload_type(&Map::new()) == other);
        }
    };
    payloads::kind(id)
}

/// Liest die Felder einer Art aus dem Original. Verweise zeigen noch auf die UUIDs der Datei.
fn read_fields(kind: &Kind, dict: &Dictionary) -> (Map<String, Value>, Map<String, Value>) {
    let mut fields = Map::new();
    let mut secrets = Map::new();
    let file_name = dict
        .get("PayloadCertificateFileName")
        .and_then(Plist::as_string)
        .unwrap_or("import");
    if kind.id == "certificate" {
        let role = dict
            .get("PayloadType")
            .and_then(Plist::as_string)
            .unwrap_or("");
        fields.insert("role".into(), json!(role));
    }
    for field in &kind.fields {
        let Some(path) = field.plist else {
            continue;
        };
        let found = get(dict, path);
        let as_text = |v: &Plist| match v {
            Plist::String(s) => Some(s.clone()),
            Plist::Integer(n) => n.as_signed().map(|n| n.to_string()),
            Plist::Data(d) => String::from_utf8(d.clone()).ok(),
            Plist::Array(items) if items.len() == 1 => match &items[0] {
                Plist::String(s) => Some(s.clone()),
                Plist::Integer(n) => n.as_signed().map(|n| n.to_string()),
                _ => None,
            },
            _ => None,
        };
        match field.input {
            Input::Bool => {
                let value = match found {
                    Some(Plist::Boolean(b)) => *b,
                    Some(Plist::Integer(n)) if field.encode == Encode::Int => {
                        n.as_signed() == Some(1)
                    }
                    _ => absent_means_true(kind, field),
                };
                fields.insert(field.key.into(), json!(value));
            }
            Input::Number { .. } => {
                if let Some(n) = found.and_then(Plist::as_signed_integer) {
                    fields.insert(field.key.into(), json!(n));
                }
            }
            Input::Text { .. } | Input::Select { .. } | Input::Ref { .. } => {
                if let Some(text) = found.and_then(as_text) {
                    fields.insert(field.key.into(), json!(text));
                }
            }
            Input::List { .. } => {
                if let Some(Plist::Array(items)) = found {
                    let texts: Vec<&str> = items.iter().filter_map(Plist::as_string).collect();
                    fields.insert(field.key.into(), json!(texts));
                }
            }
            Input::Secret { .. } => {
                if let Some(text) = found.and_then(as_text) {
                    secrets.insert(field.key.into(), json!(text));
                }
            }
            Input::File { secret, .. } => {
                if let Some(Plist::Data(data)) = found {
                    let file = json!({ "name": file_name, "data": STANDARD.encode(data) });
                    match secret {
                        true => secrets.insert(field.key.into(), file),
                        false => fields.insert(field.key.into(), file),
                    };
                }
            }
        }
    }
    // „Automatisch verbinden“ hat keinen eigenen Schlüssel, sondern setzt zwei.
    if let Some(section) = match kind.id {
        "vpn_ikev2" => Some("IKEv2"),
        "wireguard" => Some("VPN"),
        _ => None,
    } {
        let on = get(dict, &format!("{section}.OnDemandEnabled"))
            .and_then(Plist::as_signed_integer)
            == Some(1);
        fields.insert("on_demand".into(), json!(on));
    }
    (fields, secrets)
}

/// Ein Inhalt, bereit zum Speichern.
struct Ready {
    kind: &'static Kind,
    uuid: String,
    checked: payloads::Checked,
}

/// Versucht, einen Payload als Formular-Inhalt zu übernehmen. `None`, wenn dabei etwas verloren ginge.
fn as_form(
    dict: &Dictionary,
    uuid: &str,
    others: &[(String, String)],
    remap: &HashMap<String, String>,
) -> Option<Ready> {
    let kind = kind_for(dict)?;
    let (mut fields, secrets) = read_fields(kind, dict);
    for field in &kind.fields {
        if matches!(field.input, Input::Ref { .. })
            && let Some(Value::String(old)) = fields.get(field.key)
            && let Some(new) = remap.get(old)
        {
            fields.insert(field.key.into(), json!(new));
        }
    }
    let checked = payloads::check(kind, &fields, &secrets, &HashSet::new(), others).ok()?;

    // Gegenprobe: aus dem Übernommenen wieder ein Payload, verglichen Blatt für Blatt.
    let snapshot = Snapshot {
        name: String::new(),
        description: String::new(),
        organization: String::new(),
        identifier: "import".into(),
        uuid: String::new(),
        removal_date: None,
        consent_text: String::new(),
        payloads: vec![PayloadData {
            kind: kind.id.into(),
            uuid: uuid.into(),
            fields: checked.fields.clone(),
            secrets: checked.set.keys().cloned().collect(),
            marks: HashMap::new(),
        }],
    };
    let secret_map: SecretMap = HashMap::from([(uuid.to_owned(), checked.set.clone())]);
    let bytes = render::render(&snapshot, Secrets::Real(&secret_map), None).ok()?;
    let root = Plist::from_reader_xml(bytes.as_slice()).ok()?;
    let rendered = root
        .as_dictionary()?
        .get("PayloadContent")?
        .as_array()?
        .first()?;

    let (mut original, mut produced) = (HashMap::new(), HashMap::new());
    // Verweise im Original auf die neuen UUIDs umschreiben, damit der Vergleich stimmt.
    let mut source = Plist::Dictionary(dict.clone());
    rewrite_uuids(&mut source, remap);
    leaves(&source, String::new(), &mut original);
    leaves(rendered, String::new(), &mut produced);
    let meta = |path: &str| META.contains(&path);
    if original
        .iter()
        .any(|(path, value)| !meta(path) && produced.get(path) != Some(value))
    {
        return None;
    }
    // Was Mopo zusätzlich schreibt, darf nur eine Voreinstellung sein, die am Gerät nichts ändert.
    let harmless: HashSet<&str> = kind
        .fields
        .iter()
        .filter(|f| matches!(f.input, Input::Bool | Input::Select { .. }))
        .filter_map(|f| f.plist)
        .chain(DERIVED.iter().copied())
        .collect();
    if produced.keys().any(|path| {
        !meta(path) && !original.contains_key(path) && !harmless.contains(path.as_str())
    }) {
        return None;
    }
    Some(Ready {
        kind,
        uuid: uuid.into(),
        checked,
    })
}

fn rewrite_uuids(value: &mut Plist, remap: &HashMap<String, String>) {
    match value {
        Plist::String(s) => {
            if let Some(new) = remap.get(s.as_str()) {
                *s = new.clone();
            }
        }
        Plist::Array(items) => items.iter_mut().for_each(|v| rewrite_uuids(v, remap)),
        Plist::Dictionary(dict) => dict.iter_mut().for_each(|(_, v)| rewrite_uuids(v, remap)),
        _ => {}
    }
}

fn as_raw(
    dict: &Dictionary,
    uuid: &str,
    remap: &HashMap<String, String>,
) -> Result<Ready, ApiError> {
    let mut source = Plist::Dictionary(dict.clone());
    rewrite_uuids(&mut source, remap);
    let mut xml = Vec::new();
    source
        .to_writer_xml(&mut xml)
        .context("Payload als XML schreiben")?;
    let name = dict
        .get("PayloadDisplayName")
        .and_then(Plist::as_string)
        .or_else(|| dict.get("PayloadType").and_then(Plist::as_string))
        .unwrap_or("Payload");
    let name: String = name.chars().filter(|c| !c.is_control()).take(200).collect();
    let kind = payloads::kind("raw").context("Art raw fehlt")?;
    let checked = payloads::check(
        kind,
        &json!({ "name": name })
            .as_object()
            .cloned()
            .unwrap_or_default(),
        &json!({ "xml": String::from_utf8(xml).context("XML ist kein UTF-8")? })
            .as_object()
            .cloned()
            .unwrap_or_default(),
        &HashSet::new(),
        &[],
    )
    .map_err(ApiError::Invalid)?;
    Ok(Ready {
        kind,
        uuid: uuid.into(),
        checked,
    })
}

#[derive(Debug, Deserialize)]
struct ImportInput {
    /// `{name, data}` mit dem Inhalt als Base64.
    file: Value,
}

#[derive(Debug, Serialize)]
struct Imported {
    title: String,
    /// `form`: als Formular übernommen; `raw`: unverändert als roher Inhalt.
    mode: &'static str,
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::Invalid(vec![FieldError {
        field: "file".into(),
        message: message.into(),
    }])
}

fn valid_uuid(text: &str) -> bool {
    text.len() == 36
        && text.chars().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

async fn import(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Json(input): Json<ImportInput>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let data = input
        .file
        .get("data")
        .and_then(Value::as_str)
        .and_then(|d| STANDARD.decode(d).ok())
        .ok_or_else(|| invalid("Datei fehlt."))?;
    let root = file_bytes(&data).map_err(invalid)?;
    let text = |key: &str| {
        root.get(key)
            .and_then(Plist::as_string)
            .unwrap_or("")
            .to_owned()
    };
    let content: Vec<&Dictionary> = root
        .get("PayloadContent")
        .and_then(Plist::as_array)
        .map(|items| items.iter().filter_map(Plist::as_dictionary).collect())
        .unwrap_or_default();
    if content.is_empty() {
        return Err(invalid("Das Profil enthält keine Inhalte."));
    }
    if content.len() > 100 {
        return Err(invalid("Das Profil enthält mehr als 100 Inhalte."));
    }

    let name = match text("PayloadDisplayName") {
        n if n.trim().is_empty() => "Importiertes Profil".to_owned(),
        n => n.trim().chars().take(100).collect(),
    };
    let consent = root
        .get("ConsentText")
        .and_then(Plist::as_dictionary)
        .and_then(|d| d.get("default").or_else(|| d.values().next()))
        .and_then(Plist::as_string)
        .unwrap_or("");
    let profile = ProfileInput {
        name: name.clone(),
        description: text("PayloadDescription").chars().take(1000).collect(),
        organization: text("PayloadOrganization").chars().take(100).collect(),
        // Ein Datum zum Entfernen übernimmt der Import nicht: Es wäre oft schon vorbei.
        removal_date: None,
        consent_text: consent.chars().take(2000).collect(),
    }
    .checked()?;

    let mut tx = state.db.begin().await?;
    let (id, _) = profiles::insert_profile(&mut tx, &state, &profile).await?;
    // Kennung und UUID des Originals bleiben, wenn sie frei sind: Dann ersetzt das Profil aus Mopo
    // am Gerät das bisherige, statt daneben zu liegen.
    let (identifier, uuid) = (
        text("PayloadIdentifier"),
        text("PayloadUUID").to_uppercase(),
    );
    let identifier_ok = !identifier.is_empty()
        && identifier.len() <= 200
        && identifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    let mut kept_identity = false;
    if identifier_ok && valid_uuid(&uuid) {
        let done = sqlx::query(
            "UPDATE profiles SET identifier = ?1, uuid = ?2 WHERE id = ?3
               AND NOT EXISTS (SELECT 1 FROM profiles WHERE id != ?3 AND (identifier = ?1 OR uuid = ?2))",
        )
        .bind(&identifier)
        .bind(&uuid)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        kept_identity = done.rows_affected() == 1;
    }

    // UUIDs der Inhalte bleiben ebenfalls, soweit gültig und frei; Verweise ziehen mit.
    let mut remap: HashMap<String, String> = HashMap::new();
    let mut uuids = Vec::new();
    let mut seen = HashSet::new();
    for dict in &content {
        let original = dict
            .get("PayloadUUID")
            .and_then(Plist::as_string)
            .unwrap_or("");
        let upper = original.to_uppercase();
        let (taken,): (bool,) =
            sqlx::query_as("SELECT EXISTS (SELECT 1 FROM payloads WHERE uuid = ?)")
                .bind(&upper)
                .fetch_one(&mut *tx)
                .await?;
        let uuid = if valid_uuid(&upper) && !taken && seen.insert(upper.clone()) {
            upper
        } else {
            new_uuid()
        };
        if !original.is_empty() && original != uuid {
            remap.insert(original.to_owned(), uuid.clone());
        }
        uuids.push(uuid);
    }
    let others: Vec<(String, String)> = content
        .iter()
        .zip(&uuids)
        .filter_map(|(dict, uuid)| Some((uuid.clone(), kind_for(dict)?.id.to_owned())))
        .collect();

    let mut report = Vec::new();
    for (position, (dict, uuid)) in content.iter().zip(&uuids).enumerate() {
        let (ready, mode) = match as_form(dict, uuid, &others, &remap) {
            Some(ready) => (ready, "form"),
            None => (as_raw(dict, uuid, &remap)?, "raw"),
        };
        let (payload_id,): (i64,) = sqlx::query_as(
            "INSERT INTO payloads (profile_id, kind, uuid, position, fields) VALUES (?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(id)
        .bind(ready.kind.id)
        .bind(&ready.uuid)
        .bind(position as i64)
        .bind(Value::Object(ready.checked.fields.clone()).to_string())
        .fetch_one(&mut *tx)
        .await?;
        profiles::write_secrets(
            &mut tx,
            &state.config.master_key,
            payload_id,
            &ready.uuid,
            &ready.checked,
        )
        .await?;
        report.push(Imported {
            title: ready.kind.title(&ready.checked.fields),
            mode,
        });
    }
    tx.commit().await?;

    let raw = report.iter().filter(|r| r.mode == "raw").count();
    audit::record(
        &state.db,
        &user.name,
        Some((id, &name)),
        &format!(
            "Aus Datei importiert: {} Inhalte, davon {raw} unverändert als XML",
            report.len()
        ),
    )
    .await;
    let detail = profiles::read_detail(&state.db, id).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "profile": detail, "imported": report, "kept_identity": kept_identity })),
    ))
}
