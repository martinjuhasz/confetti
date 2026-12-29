//! Erzeugt aus einem Profilstand die `.mobileconfig` (XML-Plist).

use std::collections::HashMap;

use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use plist::{Dictionary, Value as Plist};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::payloads::{self, Input};

/// Ein Profilstand ohne Geheimnisse. So wird er auch je Version gespeichert.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub name: String,
    pub description: String,
    pub organization: String,
    pub identifier: String,
    pub uuid: String,
    pub payloads: Vec<PayloadData>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PayloadData {
    pub kind: String,
    pub uuid: String,
    pub fields: Map<String, Value>,
    /// Namen der gesetzten geheimen Felder.
    pub secrets: Vec<String>,
}

/// Geheimnisse je Payload-UUID und Feld.
pub type SecretMap = HashMap<String, HashMap<String, String>>;

pub enum Secrets<'a> {
    /// Echte Werte, für die Auslieferung.
    Real(&'a SecretMap),
    /// Für die Vorschau: Passwörter geschwärzt, Dateien nur benannt.
    Redacted,
}

/// Version und Zeitpunkt der Veröffentlichung; erscheinen in der Beschreibung am Gerät.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    pub number: i64,
    pub published_at: i64,
}

pub const REDACTED: &str = "••••••••";

pub fn render(snapshot: &Snapshot, secrets: Secrets, stamp: Option<Stamp>) -> Result<Vec<u8>> {
    let mut content = Vec::new();
    for payload in &snapshot.payloads {
        content.push(Plist::Dictionary(render_payload(
            snapshot, payload, &secrets,
        )?));
    }

    let status = match stamp {
        Some(s) => format!("Version {} vom {}", s.number, german_date(s.published_at)),
        None => "Entwurf, noch nicht veröffentlicht".to_owned(),
    };
    let description = if snapshot.description.is_empty() {
        status
    } else {
        format!("{}\n\n{status}", snapshot.description)
    };

    let mut top = Dictionary::new();
    top.insert("PayloadContent".into(), Plist::Array(content));
    top.insert("PayloadDescription".into(), description.into());
    top.insert("PayloadDisplayName".into(), snapshot.name.clone().into());
    top.insert(
        "PayloadIdentifier".into(),
        snapshot.identifier.clone().into(),
    );
    if !snapshot.organization.is_empty() {
        top.insert(
            "PayloadOrganization".into(),
            snapshot.organization.clone().into(),
        );
    }
    top.insert("PayloadType".into(), "Configuration".into());
    top.insert("PayloadUUID".into(), snapshot.uuid.clone().into());
    top.insert("PayloadVersion".into(), 1.into());

    let mut out = Vec::new();
    Plist::Dictionary(top).to_writer_xml(&mut out)?;
    Ok(out)
}

fn render_payload(
    snapshot: &Snapshot,
    payload: &PayloadData,
    secrets: &Secrets,
) -> Result<Dictionary> {
    let kind = payloads::kind(&payload.kind)
        .with_context(|| format!("unbekannte Payload-Art {}", payload.kind))?;
    let fields = &payload.fields;

    let mut dict = Dictionary::new();
    dict.insert("PayloadType".into(), kind.payload_type(fields).into());
    dict.insert("PayloadVersion".into(), 1.into());
    dict.insert(
        "PayloadIdentifier".into(),
        format!("{}.{}", snapshot.identifier, payload.uuid).into(),
    );
    dict.insert("PayloadUUID".into(), payload.uuid.clone().into());
    dict.insert("PayloadDisplayName".into(), kind.title(fields).into());

    let secret = |key: &str| -> Result<Option<String>> {
        if !payload.secrets.iter().any(|s| s == key) {
            return Ok(None);
        }
        match secrets {
            Secrets::Redacted => Ok(Some(REDACTED.to_owned())),
            Secrets::Real(map) => map
                .get(&payload.uuid)
                .and_then(|m| m.get(key))
                .cloned()
                .map(Some)
                .with_context(|| format!("Geheimnis {key} fehlt")),
        }
    };

    for field in &kind.fields {
        let Some(plist_key) = field.plist else {
            continue;
        };
        if !kind.visible(field, fields) {
            continue;
        }
        let value = match field.input {
            Input::Secret { .. } => secret(field.key)?.map(Plist::String),
            Input::File {
                secret: is_secret, ..
            } => {
                let name = fields
                    .get(field.key)
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("datei");
                let data = if is_secret {
                    secret(field.key)?
                } else {
                    fields
                        .get(field.key)
                        .and_then(|f| f.get("data"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                };
                match (data, secrets) {
                    (None, _) => None,
                    (Some(_), Secrets::Redacted) if is_secret => Some(Plist::String(format!(
                        "(Datei {name}, verschlüsselt gespeichert)"
                    ))),
                    (Some(data), Secrets::Redacted) => {
                        let size = STANDARD.decode(&data).map(|b| b.len()).unwrap_or(0);
                        Some(Plist::String(format!("(Datei {name}, {size} Bytes)")))
                    }
                    (Some(data), Secrets::Real(_)) => Some(Plist::Data(
                        STANDARD
                            .decode(data)
                            .context("Dateiinhalt ist kein Base64")?,
                    )),
                }
            }
            _ => match fields.get(field.key) {
                Some(Value::String(s)) => Some(Plist::String(s.clone())),
                Some(Value::Bool(b)) => Some(Plist::Boolean(*b)),
                Some(Value::Number(n)) => n.as_i64().map(|n| Plist::Integer(n.into())),
                _ => None,
            },
        };
        if let Some(value) = value {
            dict.insert(plist_key.into(), value);
        }
    }

    // Was sich nicht eins zu eins aus einem Feld ergibt.
    match kind.id {
        "subscribed_calendar" => {
            let https = fields
                .get("url")
                .and_then(Value::as_str)
                .is_some_and(|u| u.starts_with("https://"));
            dict.insert("SubCalAccountUseSSL".into(), https.into());
        }
        "certificate" | "identity" => {
            if let Some(name) = fields
                .get("content")
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
            {
                dict.insert("PayloadCertificateFileName".into(), name.into());
            }
        }
        _ => {}
    }
    Ok(dict)
}

/// Datum als `TT.MM.JJJJ` (UTC).
pub fn german_date(unix_seconds: i64) -> String {
    // Umrechnung nach Howard Hinnant, „days_from_civil" rückwärts.
    let z = unix_seconds.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day:02}.{month:02}.{year}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datum() {
        assert_eq!(german_date(0), "01.01.1970");
        assert_eq!(german_date(951_782_400), "29.02.2000");
        assert_eq!(german_date(1_798_502_400), "29.12.2026");
        assert_eq!(german_date(1_798_588_799), "29.12.2026");
    }
}
