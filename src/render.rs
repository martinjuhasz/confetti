//! Erzeugt aus einem Profilstand die `.mobileconfig` (XML-Plist).

use std::collections::HashMap;

use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use plist::{Dictionary, Value as Plist};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::payloads::{self, Encode, Input};

/// Ein Profilstand ohne Geheimnisse. So wird er auch je Version gespeichert.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub name: String,
    pub description: String,
    pub organization: String,
    pub identifier: String,
    pub uuid: String,
    /// Tag (JJJJ-MM-TT), an dem das Gerät das Profil von selbst entfernt.
    #[serde(default)]
    pub removal_date: Option<String>,
    /// Text, den das Gerät vor der Installation anzeigt.
    #[serde(default)]
    pub consent_text: String,
    pub payloads: Vec<PayloadData>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PayloadData {
    pub kind: String,
    pub uuid: String,
    pub fields: Map<String, Value>,
    /// Namen der gesetzten geheimen Felder.
    pub secrets: Vec<String>,
    /// Fingerabdruck je Geheimnis, nur in veröffentlichten Ständen; dient dem Vergleich zweier Versionen.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub marks: HashMap<String, String>,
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
    if let Some(t) = snapshot.removal_date.as_deref().and_then(day_to_unix) {
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(t as u64);
        top.insert("RemovalDate".into(), Plist::Date(at.into()));
    }
    if !snapshot.consent_text.is_empty() {
        let mut consent = Dictionary::new();
        consent.insert("default".into(), snapshot.consent_text.clone().into());
        top.insert("ConsentText".into(), Plist::Dictionary(consent));
    }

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
    if kind.id == "raw" {
        // Der Inhalt kommt unverändert aus dem gespeicherten XML; nur die Kennungen setzt Mopo.
        if let Secrets::Real(map) = secrets {
            let xml = map
                .get(&payload.uuid)
                .and_then(|m| m.get("xml"))
                .context("Inhalt des rohen Payloads fehlt")?;
            dict = payloads::parse_raw(xml).map_err(anyhow::Error::msg)?.1;
        } else {
            dict.insert("(Inhalt)".into(), "(XML, verschlüsselt gespeichert)".into());
        }
        if !dict.contains_key("PayloadDisplayName") {
            dict.insert("PayloadDisplayName".into(), kind.title(fields).into());
        }
        if !dict.contains_key("PayloadVersion") {
            dict.insert("PayloadVersion".into(), 1.into());
        }
        dict.insert("PayloadType".into(), kind.payload_type(fields).into());
        dict.insert(
            "PayloadIdentifier".into(),
            format!("{}.{}", snapshot.identifier, payload.uuid).into(),
        );
        dict.insert("PayloadUUID".into(), payload.uuid.clone().into());
        return Ok(dict);
    }
    dict.insert("PayloadType".into(), kind.payload_type(fields).into());
    dict.insert("PayloadVersion".into(), 1.into());
    dict.insert(
        "PayloadIdentifier".into(),
        format!("{}.{}", snapshot.identifier, payload.uuid).into(),
    );
    dict.insert("PayloadUUID".into(), payload.uuid.clone().into());
    dict.insert("PayloadDisplayName".into(), kind.title(fields).into());
    for (path, value) in &kind.fixed {
        if let Some(value) = from_json(value) {
            insert_path(&mut dict, path, value);
        }
    }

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
            _ => fields.get(field.key).and_then(from_json),
        };
        let redacted = matches!(secrets, Secrets::Redacted)
            && matches!(field.input, Input::Secret { .. } | Input::File { .. });
        if let Some(value) = value {
            // Geschwärzte Werte bleiben lesbarer Text, auch wo im echten Profil Binärdaten stehen.
            let value = if redacted {
                value
            } else {
                encode(value, field.encode)
            };
            insert_path(&mut dict, plist_key, value);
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
        "ldap" => {
            // Ohne Suchbasis ist der Sucheintrag ungültig; dann entfällt er ganz.
            if !fields.contains_key("search_base") {
                dict.remove("LDAPSearchSettings");
            }
        }
        "vpn_ikev2" | "wireguard" => {
            let section = if kind.id == "wireguard" {
                "VPN"
            } else {
                "IKEv2"
            };
            if kind.id == "vpn_ikev2" && fields.get("auth").and_then(Value::as_str) == Some("None")
            {
                insert_path(&mut dict, "IKEv2.ExtendedAuthEnabled", 1.into());
            }
            if fields.get("on_demand") == Some(&Value::Bool(true)) {
                let mut rule = Dictionary::new();
                rule.insert("Action".into(), "Connect".into());
                insert_path(&mut dict, &format!("{section}.OnDemandEnabled"), 1.into());
                insert_path(
                    &mut dict,
                    &format!("{section}.OnDemandRules"),
                    Plist::Array(vec![Plist::Dictionary(rule)]),
                );
            }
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

/// Setzt in ein fertiges Profil die Werte einer Variante ein: überall, wo `{{name}}` steht.
pub fn substitute(profile: &[u8], values: &HashMap<String, String>) -> Result<Vec<u8>> {
    fn walk(value: &mut Plist, values: &HashMap<String, String>) {
        match value {
            Plist::String(s) if s.contains("{{") => *s = payloads::fill(s, values),
            Plist::Data(bytes) => {
                // Manche Geheimnisse stehen als Binärdaten im Profil (etwa der Schlüssel eines IPsec-VPN).
                if let Ok(text) = std::str::from_utf8(bytes)
                    && text.contains("{{")
                {
                    *bytes = payloads::fill(text, values).into_bytes();
                }
            }
            Plist::Array(items) => items.iter_mut().for_each(|v| walk(v, values)),
            Plist::Dictionary(dict) => dict.iter_mut().for_each(|(_, v)| walk(v, values)),
            _ => {}
        }
    }
    let mut root = Plist::from_reader_xml(profile).context("fertiges Profil lesen")?;
    // Name und Beschreibung des Profils bleiben, wie sie sind; ersetzt wird nur in den Inhalten.
    if let Some(Plist::Array(content)) = root
        .as_dictionary_mut()
        .and_then(|d| d.get_mut("PayloadContent"))
    {
        content.iter_mut().for_each(|v| walk(v, values));
    }
    let mut out = Vec::new();
    root.to_writer_xml(&mut out)?;
    Ok(out)
}

/// Einfache JSON-Werte als Plist; Listen nur aus Texten und Zahlen.
fn from_json(value: &Value) -> Option<Plist> {
    match value {
        Value::String(s) => Some(Plist::String(s.clone())),
        Value::Bool(b) => Some(Plist::Boolean(*b)),
        Value::Number(n) => n.as_i64().map(|n| Plist::Integer(n.into())),
        Value::Array(items) => Some(Plist::Array(items.iter().filter_map(from_json).collect())),
        _ => None,
    }
}

fn encode(value: Plist, encode: Encode) -> Plist {
    let as_int = |v: &Plist| match v {
        Plist::Boolean(b) => Some(i64::from(*b)),
        Plist::String(s) => s.parse().ok(),
        Plist::Integer(n) => n.as_signed(),
        _ => None,
    };
    match encode {
        Encode::Plain => value,
        Encode::Int => as_int(&value)
            .map(|n| Plist::Integer(n.into()))
            .unwrap_or(value),
        Encode::Data => match value {
            Plist::String(s) => Plist::Data(s.into_bytes()),
            other => other,
        },
        Encode::Array => Plist::Array(vec![value]),
        Encode::IntArray => match as_int(&value) {
            Some(n) => Plist::Array(vec![Plist::Integer(n.into())]),
            None => Plist::Array(vec![value]),
        },
    }
}

/// Setzt einen Wert unter einem Pfad wie `IKEv2.RemoteAddress`. Der Abschnitt `0` steht für den
/// einzigen Eintrag einer Liste (`APNs.0.Name`).
fn insert_path(dict: &mut Dictionary, path: &str, value: Plist) {
    let parts: Vec<&str> = path.split('.').collect();
    put(dict, &parts, value);
}

fn put(dict: &mut Dictionary, parts: &[&str], value: Plist) {
    let [first, rest @ ..] = parts else { return };
    if rest.is_empty() {
        dict.insert((*first).into(), value);
        return;
    }
    let (in_list, rest) = match rest {
        ["0", tail @ ..] => (true, tail),
        _ => (false, rest),
    };
    if !dict.contains_key(first) {
        let inner = Plist::Dictionary(Dictionary::new());
        dict.insert(
            (*first).into(),
            if in_list {
                Plist::Array(vec![inner])
            } else {
                inner
            },
        );
    }
    let inner = match dict.get_mut(first) {
        Some(Plist::Dictionary(d)) => Some(d),
        Some(Plist::Array(items)) => items.first_mut().and_then(Plist::as_dictionary_mut),
        _ => None,
    };
    if let Some(inner) = inner {
        put(inner, rest, value);
    }
}

/// Unix-Sekunden (UTC, Mitternacht) eines Tages im Format JJJJ-MM-TT.
pub fn day_to_unix(day: &str) -> Option<i64> {
    let mut parts = day.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days_in = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(2000..=2200).contains(&y)
        || !(1..=12).contains(&m)
        || d < 1
        || d > days_in[(m - 1) as usize]
    {
        return None;
    }
    // Tage seit 1970-01-01 (Howard Hinnant, days_from_civil).
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146097 + doe - 719468) * 86400)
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
        assert_eq!(day_to_unix("2026-12-29"), Some(1_798_502_400));
        assert_eq!(day_to_unix("2000-02-29"), Some(951_782_400));
        for bad in ["2026-02-29", "2026-13-01", "26-1-1", "2026-12-29T00", ""] {
            assert_eq!(day_to_unix(bad), None, "{bad}");
        }
    }

    #[test]
    fn pfade() {
        let mut dict = Dictionary::new();
        insert_path(&mut dict, "A.B", "x".into());
        insert_path(&mut dict, "A.C", 1.into());
        insert_path(&mut dict, "L.0.Name", "n".into());
        insert_path(&mut dict, "L.0.Port", 2.into());
        let a = dict["A"].as_dictionary().unwrap();
        assert_eq!(
            (a["B"].as_string(), a["C"].as_signed_integer()),
            (Some("x"), Some(1))
        );
        let list = dict["L"].as_array().unwrap();
        assert_eq!(list.len(), 1);
        let item = list[0].as_dictionary().unwrap();
        assert_eq!(
            (item["Name"].as_string(), item["Port"].as_signed_integer()),
            (Some("n"), Some(2))
        );
    }
}
