//! Import of existing `.mobileconfig` files.
//!
//! Each payload becomes a form payload where possible. The round trip decides: if conf:etti does not
//! reproduce every key of the original with the same value from what it took over, the payload is
//! kept unchanged as a raw payload. That way nothing is lost on import.

use std::collections::{HashMap, HashSet};

use anyhow::Context;
use axum::{Json, extract::State, http::StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use plist::{Dictionary, Value as Plist};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    AppState, audit,
    crypto::new_uuid,
    declarations,
    error::ApiError,
    i18n::{t, tf},
    payloads::{self, Encode, Field, FieldError, Input, Kind},
    profiles::{self, ProfileDetail, ProfileInput},
    render::{self, PayloadData, SecretMap, Secrets, Snapshot},
    session::CurrentUser,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(import))
}

/// Keys that every payload carries and that conf:etti sets itself.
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

/// Keys that conf:etti derives from other settings and that may be absent in the original.
const DERIVED: &[&str] = &["SubCalAccountUseSSL", "PayloadContent.Key Type"];

/// Selections whose default in the form differs from what the device assumes when the key is absent.
const NOT_THE_DEFAULT: &[&str] = &[
    "PayloadContent.Keysize",
    "PayloadContent.Key Usage",
    "UsageFlags",
];

/// What Apple assumes when a yes/no key is absent, where that is “yes”. All others count as “no”.
/// Source: `default` in the `apple/device-management` schema, as of December 2026.
fn absent_means_true(kind: &Kind, field: &Field) -> bool {
    let key = field.plist.unwrap_or("");
    kind.id == "restrictions" && key.starts_with("allow")
        || matches!(
            key,
            "AutoJoin"
                | "LDAPAccountUseSSL"
                | "CalDAVUseSSL"
                | "CardDAVUseSSL"
                | "IsRemovable"
                | "EnableMail"
                | "EnableContacts"
                | "EnableCalendars"
                | "EnableReminders"
                | "EnableNotes"
                | "IKEv2.ExcludeLocalNetworks"
                | "IKEv2.ExcludeCellularServices"
                | "IKEv2.ExcludeAPNs"
                | "IKEv2.ExcludeDeviceCommunication"
                | "PayloadContent.KeyIsExtractable"
        )
}

fn file_bytes(data: &[u8]) -> Result<Dictionary, String> {
    // A signed profile is a CMS envelope; the actual profile sits inside it as plain text.
    let start = data
        .windows(5)
        .position(|w| w == b"<?xml")
        .or_else(|| data.windows(6).position(|w| w == b"<plist"));
    let end = data.windows(8).rposition(|w| w == b"</plist>");
    let xml = match (start, end) {
        (Some(start), Some(end)) if start < end => &data[start..end + 8],
        _ => return Err(t("The file does not contain a profile in XML format.").into()),
    };
    let root = Plist::from_reader_xml(xml)
        .map_err(|e| tf("The file is not a valid profile: {error}", &[("error", &e)]))?
        .into_dictionary()
        .ok_or_else(|| t("The file is not a valid profile."))?;
    if root.contains_key("EncryptedPayloadContent") {
        return Err(t("Encrypted profiles cannot be imported.").into());
    }
    if root.get("PayloadType").and_then(Plist::as_string) != Some("Configuration") {
        return Err(t(
            "The file is not a configuration profile (PayloadType is not “Configuration”).",
        )
        .into());
    }
    Ok(root)
}

fn get<'a>(dict: &'a Dictionary, path: &str) -> Option<&'a Plist> {
    let mut parts = path.split('.');
    let mut current = dict.get(parts.next()?)?;
    for part in parts {
        current = match (part, current) {
            (index, Plist::Array(items)) => items.get(index.parse::<usize>().ok()?)?,
            (key, Plist::Dictionary(d)) => d.get(key)?,
            _ => return None,
        };
    }
    Some(current)
}

/// All leaves of a payload as path → value. Lists of simple values count as one leaf.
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
    let dict = &declarations::unwrap(dict);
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
        "com.apple.vpn.managed.applayer" if text("VPNType") == Some("IKEv2") => "vpn_domains",
        "com.apple.wifi.managed" => match dict.contains_key("EAPClientConfiguration") {
            true => "wifi_enterprise",
            false => "wifi",
        },
        "com.apple.security.root" | "com.apple.security.pkcs1" => "certificate",
        other => {
            return payloads::kinds().iter().find(|k| {
                let own = k.declaration();
                k.id != "raw" && own.unwrap_or(k.payload_type(&Map::new())) == other
            });
        }
    };
    payloads::kind(id)
}

/// Reads the fields of a kind from the original. References still point to the UUIDs of the file.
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
                    let texts: Vec<String> = match field.encode {
                        Encode::Subject => items.iter().filter_map(subject_part).collect(),
                        _ => items
                            .iter()
                            .filter_map(Plist::as_string)
                            .map(str::to_owned)
                            .collect(),
                    };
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
    // “Connect automatically” has no key of its own; it sets two.
    if let Some(section) = match kind.id {
        "vpn_ikev2" => Some("IKEv2"),
        "vpn_ipsec" => Some("IPSec"),
        "wireguard" => Some("VPN"),
        _ => None,
    } {
        let on = get(dict, &format!("{section}.OnDemandEnabled"))
            .and_then(Plist::as_signed_integer)
            == Some(1);
        fields.insert("on_demand".into(), json!(on));
        let path = format!("{section}.OnDemandRules");
        let ssids = excluded_ssids(dict, &path);
        // The rule after the exception says when to connect. What does not fit the form shows in the comparison.
        let rule = format!("{path}.{}", usize::from(ssids.is_some()));
        if on {
            fields.extend(ssids.map(|s| ("on_demand_exclude_ssids".into(), s)));
            for (field, key) in [
                ("on_demand_network", "InterfaceTypeMatch"),
                ("on_demand_domains", "ActionParameters.0.Domains"),
                (
                    "on_demand_probe",
                    "ActionParameters.0.RequiredURLStringProbe",
                ),
            ] {
                let value = match get(dict, &format!("{rule}.{key}")) {
                    Some(Plist::String(s)) => json!(s),
                    Some(Plist::Array(items)) => {
                        json!(
                            items
                                .iter()
                                .filter_map(Plist::as_string)
                                .collect::<Vec<_>>()
                        )
                    }
                    _ => continue,
                };
                fields.insert(field.into(), value);
            }
        }
    }
    if kind.id == "dns"
        && let Some(ssids) = excluded_ssids(dict, "OnDemandRules")
    {
        fields.insert("exclude_ssids".into(), ssids);
    }
    (fields, secrets)
}

/// `[["CN", "robin"]]` as `CN=robin`.
fn subject_part(part: &Plist) -> Option<String> {
    let [pair] = part.as_array()?.as_slice() else {
        return None;
    };
    match pair.as_array()?.as_slice() {
        [name, value] => Some(format!("{}={}", name.as_string()?, value.as_string()?)),
        _ => None,
    }
}

/// The Wi-Fi networks that a leading “Disconnect” rule exempts.
fn excluded_ssids(dict: &Dictionary, path: &str) -> Option<Value> {
    let first = get(dict, path)?.as_array()?.first()?.as_dictionary()?;
    let text = |key: &str| first.get(key).and_then(Plist::as_string);
    if text("Action") != Some("Disconnect") || text("InterfaceTypeMatch") != Some("WiFi") {
        return None;
    }
    let ssids: Vec<&str> = first
        .get("SSIDMatch")?
        .as_array()?
        .iter()
        .filter_map(Plist::as_string)
        .collect();
    (!ssids.is_empty()).then(|| json!(ssids))
}

/// A payload, ready to be stored.
struct Ready {
    kind: &'static Kind,
    uuid: String,
    checked: payloads::Checked,
}

/// Tries to take a payload over as a form payload. `None` if something would be lost.
fn as_form(
    dict: &Dictionary,
    uuid: &str,
    others: &[(String, String)],
    remap: &HashMap<String, String>,
) -> Option<Ready> {
    let kind = kind_for(dict)?;
    let dict = &*declarations::unwrap(dict);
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

    // Round trip: render a payload from what was taken over and compare leaf by leaf.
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
        .first()?
        .as_dictionary()?;
    let rendered = Plist::Dictionary(declarations::unwrap(rendered).into_owned());

    let (mut original, mut produced) = (HashMap::new(), HashMap::new());
    // Rewrite references in the original to the new UUIDs so that the comparison holds.
    let mut source = Plist::Dictionary(dict.clone());
    rewrite_uuids(&mut source, remap);
    leaves(&source, String::new(), &mut original);
    leaves(&rendered, String::new(), &mut produced);
    let meta = |path: &str| META.contains(&path);
    if original
        .iter()
        .any(|(path, value)| !meta(path) && produced.get(path) != Some(value))
    {
        return None;
    }
    // Anything conf:etti writes in addition must be a default that changes nothing on the device.
    let harmless: HashSet<&str> = kind
        .fields
        .iter()
        .filter(|f| matches!(f.input, Input::Bool | Input::Select { .. }))
        .filter_map(|f| f.plist)
        .filter(|path| !NOT_THE_DEFAULT.contains(path))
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
        .context("writing the payload as XML")?;
    let name = dict
        .get("PayloadDisplayName")
        .and_then(Plist::as_string)
        .or_else(|| dict.get("PayloadType").and_then(Plist::as_string))
        .unwrap_or("Payload");
    let name: String = name.chars().filter(|c| !c.is_control()).take(200).collect();
    let kind = payloads::kind("raw").context("kind raw is missing")?;
    let checked = payloads::check(
        kind,
        &json!({ "name": name })
            .as_object()
            .cloned()
            .unwrap_or_default(),
        &json!({ "xml": String::from_utf8(xml).context("XML is not UTF-8")? })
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

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct ImportInput {
    #[schema(value_type = ImportFile)]
    file: Value,
}

/// Only describes `ImportInput::file` in the API description.
#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
struct ImportFile {
    /// File name; not used.
    name: Option<String>,
    /// The file as Base64.
    data: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ImportResult {
    profile: ProfileDetail,
    /// One entry per payload of the file, in its order.
    imported: Vec<Imported>,
    /// The profile kept identifier and UUID of the file, so it replaces the original on a device.
    kept_identity: bool,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct Imported {
    title: String,
    /// `form`: taken over as a form; `raw`: unchanged as a raw payload.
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

/// Imports a `.mobileconfig` file as a new profile; signed files work too.
///
/// A payload becomes a form payload only if the form reproduces every key of the original with the same value;
/// otherwise it is kept verbatim as kind `raw`.
#[utoipa::path(post, path = "/profiles/import", tag = "Profiles", request_body = ImportInput, responses(
    (status = 201, description = "The new profile and what became of each payload", body = ImportResult)
))]
async fn import(
    CurrentUser(user): CurrentUser,
    State(state): State<AppState>,
    Json(input): Json<ImportInput>,
) -> Result<(StatusCode, Json<ImportResult>), ApiError> {
    let data = input
        .file
        .get("data")
        .and_then(Value::as_str)
        .and_then(|d| STANDARD.decode(d).ok())
        .ok_or_else(|| invalid(t("File is missing.")))?;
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
        return Err(invalid(t("The profile contains no payloads.")));
    }
    if content.len() > 100 {
        return Err(invalid(t("The profile contains more than 100 payloads.")));
    }

    let name = match text("PayloadDisplayName") {
        n if n.trim().is_empty() => t("Imported profile").to_owned(),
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
        // The import does not take over a removal date: it would often be in the past already.
        removal_date: None,
        consent_text: consent.chars().take(2000).collect(),
    }
    .checked()?;

    let mut tx = state.db.begin().await?;
    let (id, _) = profiles::insert_profile(&mut tx, &state, &profile).await?;
    // Identifier and UUID of the original are kept if they are free: then the profile from conf:etti
    // replaces the existing one on the device instead of sitting next to it.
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

    // UUIDs of the payloads are kept too, where valid and free; references follow.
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
        &user.name,
        Some((id, &name)),
        &tf(
            "Imported from file: {count} payloads, {raw} of them unchanged as XML",
            &[("count", &report.len()), ("raw", &raw)],
        ),
    );
    let detail = profiles::read_detail(&state, id).await?;
    Ok((
        StatusCode::CREATED,
        Json(ImportResult {
            profile: detail,
            imported: report,
            kept_identity,
        }),
    ))
}
