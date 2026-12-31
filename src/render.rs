//! Renders the `.mobileconfig` (XML plist) from the state of a profile.

use std::collections::HashMap;

use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use plist::{Dictionary, Value as Plist};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    declarations,
    i18n::{self, t, tf},
    payloads::{self, Encode, Input},
};

/// The state of a profile without its secrets. This is also what is stored for each version.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub name: String,
    pub description: String,
    pub organization: String,
    pub identifier: String,
    pub uuid: String,
    /// Day (YYYY-MM-DD) on which the device removes the profile by itself.
    #[serde(default)]
    pub removal_date: Option<String>,
    /// Text the device shows before installing.
    #[serde(default)]
    pub consent_text: String,
    pub payloads: Vec<PayloadData>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PayloadData {
    pub kind: String,
    pub uuid: String,
    pub fields: Map<String, Value>,
    /// Names of the secret fields that are set.
    pub secrets: Vec<String>,
    /// Fingerprint of each secret, only in published states; used to compare two versions.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub marks: HashMap<String, String>,
}

/// Secrets by payload UUID and field.
pub type SecretMap = HashMap<String, HashMap<String, String>>;

pub enum Secrets<'a> {
    /// Real values, for delivery.
    Real(&'a SecretMap),
    /// For the preview: passwords redacted, files only named.
    Redacted,
}

/// Version and time of publication; shown in the description on the device.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    pub number: i64,
    pub published_at: i64,
}

/// Accounts whose passwords iOS may drop when a new version is installed over the old one, although the
/// new version contains them. Seen on iOS 27.2.1 for calendars and contacts; mail is included as a precaution.
const LOSES_PASSWORDS: [&str; 3] = [
    "com.apple.mail.managed",
    "com.apple.caldav.account",
    "com.apple.carddav.account",
];

/// Whether the old version should be removed from the device before one with these payloads is installed.
pub fn remove_old_first(content: &[Plist]) -> bool {
    has_type(content, |kind| LOSES_PASSWORDS.contains(&kind))
}

/// Whether a payload of a type that `wanted` accepts is among them.
pub fn has_type(content: &[Plist], wanted: impl Fn(&str) -> bool) -> bool {
    content
        .iter()
        .filter_map(|payload| payload.as_dictionary()?.get("PayloadType")?.as_string())
        .any(wanted)
}

pub const REDACTED: &str = "••••••••";

pub fn render(snapshot: &Snapshot, secrets: Secrets, stamp: Option<Stamp>) -> Result<Vec<u8>> {
    let mut content = Vec::new();
    let mut airplay = None;
    for payload in &snapshot.payloads {
        let mut dict = render_payload(snapshot, payload, &secrets)?;
        // iOS takes only one AirPlay payload per device; it holds the passwords of all destinations.
        if payload.kind == "airplay" {
            if let Some(first) = airplay {
                let more = dict.remove("Passwords").and_then(Plist::into_array);
                if let Some(Plist::Array(all)) = content
                    .get_mut(first)
                    .and_then(Plist::as_dictionary_mut)
                    .and_then(|d| d.get_mut("Passwords"))
                {
                    all.extend(more.into_iter().flatten());
                }
                continue;
            }
            airplay = Some(content.len());
        }
        content.push(Plist::Dictionary(dict));
    }

    let status = match stamp {
        Some(s) => tf(
            "Version {number} of {date}",
            &[("number", &s.number), ("date", &i18n::date(s.published_at))],
        ),
        None => t("Draft, not yet published").to_owned(),
    };
    let mut description = if snapshot.description.is_empty() {
        status
    } else {
        format!("{}\n\n{status}", snapshot.description)
    };
    // iOS shows the description before installing.
    if remove_old_first(&content) {
        description.push_str("\n\n");
        description.push_str(t(
            "Is an older version of this profile installed? Remove it first, otherwise the device may ask for passwords.",
        ));
    }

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
    if let Some(seconds) = snapshot.removal_date.as_deref().and_then(day_to_unix) {
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds as u64);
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
        .with_context(|| format!("unknown payload kind {}", payload.kind))?;
    let fields = &payload.fields;

    let mut dict = Dictionary::new();
    if kind.id == "raw" {
        // The content comes unchanged from the stored XML; conf:etti only sets the identifiers.
        if let Secrets::Real(map) = secrets {
            let xml = map
                .get(&payload.uuid)
                .and_then(|m| m.get("xml"))
                .context("content of the raw payload is missing")?;
            dict = payloads::parse_raw(xml).map_err(anyhow::Error::msg)?.1;
        } else {
            dict.insert(t("(Content)").into(), t("(XML, stored encrypted)").into());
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
                .with_context(|| format!("secret {key} is missing")),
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
                    .unwrap_or_else(|| t("file"));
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
                    (Some(_), Secrets::Redacted) if is_secret => Some(Plist::String(tf(
                        "(File {name}, stored encrypted)",
                        &[("name", &name)],
                    ))),
                    (Some(data), Secrets::Redacted) => {
                        let size = STANDARD.decode(&data).map(|b| b.len()).unwrap_or(0);
                        Some(Plist::String(tf(
                            "(File {name}, {size} bytes)",
                            &[("name", &name), ("size", &size)],
                        )))
                    }
                    (Some(data), Secrets::Real(_)) => Some(Plist::Data(
                        STANDARD
                            .decode(data)
                            .context("file content is not Base64")?,
                    )),
                }
            }
            _ => fields.get(field.key).and_then(from_json),
        };
        let redacted = matches!(secrets, Secrets::Redacted)
            && matches!(field.input, Input::Secret { .. } | Input::File { .. });
        if let Some(value) = value {
            // Redacted values stay readable text, even where the real profile holds binary data.
            let value = if redacted {
                value
            } else {
                encode(value, field.encode)
            };
            insert_path(&mut dict, plist_key, value);
        }
    }

    // Whatever does not follow one to one from a field.
    match kind.id {
        "mail" => {
            // `OutgoingPasswordSameAsIncomingPassword` only makes iOS ask once for both passwords. It does
            // not apply a password from the profile to outgoing mail, so that one is written out.
            if dict.get("OutgoingPasswordSameAsIncomingPassword") == Some(&Plist::Boolean(true))
                && let Some(password) = dict.get("IncomingPassword").cloned()
            {
                dict.insert("OutgoingPassword".into(), password);
                dict.insert(
                    "OutgoingPasswordSameAsIncomingPassword".into(),
                    false.into(),
                );
            }
        }
        "subscribed_calendar" => {
            let https = fields
                .get("url")
                .and_then(Value::as_str)
                .is_some_and(|u| u.starts_with("https://"));
            dict.insert("SubCalAccountUseSSL".into(), https.into());
        }
        "ldap" => {
            // Without a search base the search entry is invalid; it is dropped entirely.
            if !fields.contains_key("search_base") {
                dict.remove("LDAPSearchSettings");
            }
        }
        "vpn_ikev2" | "vpn_domains" | "vpn_ipsec" | "wireguard" => {
            let section = match kind.id {
                "wireguard" => "VPN",
                "vpn_ipsec" => "IPSec",
                _ => "IKEv2",
            };
            if kind.id == "vpn_domains" {
                // Accounts refer to the VPN by this, see `account_vpn`.
                dict.insert("VPNUUID".into(), payload.uuid.clone().into());
            }
            if section == "IKEv2" && fields.get("auth").and_then(Value::as_str) == Some("None") {
                insert_path(&mut dict, "IKEv2.ExtendedAuthEnabled", 1.into());
            }
            if fields.get("on_demand") == Some(&Value::Bool(true)) {
                insert_path(&mut dict, &format!("{section}.OnDemandEnabled"), 1.into());
                insert_path(
                    &mut dict,
                    &format!("{section}.OnDemandRules"),
                    on_demand_rules(
                        texts(fields, "on_demand_exclude_ssids"),
                        connect_rule(fields),
                    ),
                );
            }
        }
        "dns" => {
            // Without rules the settings always apply.
            let ssids = texts(fields, "exclude_ssids");
            if !ssids.is_empty() {
                dict.insert(
                    "OnDemandRules".into(),
                    on_demand_rules(ssids, action("Connect")),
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
    if kind.id.starts_with("vpn_")
        && let Some(Plist::Dictionary(dns)) = dict.get_mut("DNS")
    {
        // Domains alone mean nothing without a server.
        if dns.contains_key("ServerAddresses") {
            dns.insert("DNSProtocol".into(), "Cleartext".into());
        } else {
            dict.remove("DNS");
        }
    }
    if let Some(declaration) = kind.declaration() {
        let (meta, settings) = dict
            .into_iter()
            .partition(|(key, _)| key.starts_with("Payload"));
        dict = meta;
        let readable = matches!(secrets, Secrets::Redacted);
        dict.insert(
            "Declarations".into(),
            declarations::wrap(declaration, &payload.uuid, settings, readable),
        );
    }
    Ok(dict)
}

/// The entries of a list field.
fn texts(fields: &Map<String, Value>, key: &str) -> Vec<Plist> {
    let items = fields.get(key).and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| Plist::String(s.into()))
        .collect()
}

/// Off in the named Wi-Fi networks, otherwise as `main` says.
fn on_demand_rules(except_ssids: Vec<Plist>, main: Dictionary) -> Plist {
    let mut rules = Vec::new();
    if !except_ssids.is_empty() {
        let mut exclude = Dictionary::new();
        exclude.insert("Action".into(), "Disconnect".into());
        exclude.insert("InterfaceTypeMatch".into(), "WiFi".into());
        exclude.insert("SSIDMatch".into(), Plist::Array(except_ssids));
        rules.push(Plist::Dictionary(exclude));
    }
    let limited = main.contains_key("InterfaceTypeMatch");
    rules.push(Plist::Dictionary(main));
    if limited {
        rules.push(Plist::Dictionary(action("Disconnect")));
    }
    Plist::Array(rules)
}

fn action(name: &str) -> Dictionary {
    Dictionary::from_iter([("Action", Plist::from(name))])
}

/// The rule for connecting: at once, or only when one of the domains is needed.
fn connect_rule(fields: &Map<String, Value>) -> Dictionary {
    let text = |key: &str| fields.get(key).and_then(Value::as_str);
    let domains = texts(fields, "on_demand_domains");
    let mut rule = if domains.is_empty() {
        action("Connect")
    } else {
        let mut parameters = Dictionary::new();
        parameters.insert("Domains".into(), Plist::Array(domains));
        parameters.insert("DomainAction".into(), "ConnectIfNeeded".into());
        if let Some(probe) = text("on_demand_probe") {
            parameters.insert("RequiredURLStringProbe".into(), probe.into());
        }
        let mut rule = action("EvaluateConnection");
        rule.insert(
            "ActionParameters".into(),
            Plist::Array(vec![Plist::Dictionary(parameters)]),
        );
        rule
    };
    if let Some(network) = text("on_demand_network").filter(|n| *n != "Any") {
        rule.insert("InterfaceTypeMatch".into(), network.into());
    }
    rule
}

/// Fills the values of a variant into a finished profile: wherever it says `{{name}}`.
pub fn substitute(profile: &[u8], values: &HashMap<String, String>) -> Result<Vec<u8>> {
    fn walk(value: &mut Plist, values: &HashMap<String, String>) {
        match value {
            Plist::String(s) if s.contains("{{") => *s = payloads::fill(s, values),
            Plist::Data(bytes) => {
                // Some secrets are binary data in the profile (such as the key of an IPsec VPN).
                if let Ok(text) = std::str::from_utf8(bytes)
                    && text.contains("{{")
                {
                    *bytes = declarations::fill(text, values)
                        .unwrap_or_else(|| payloads::fill(text, values).into_bytes());
                }
            }
            Plist::Array(items) => items.iter_mut().for_each(|v| walk(v, values)),
            Plist::Dictionary(dict) => dict.iter_mut().for_each(|(_, v)| walk(v, values)),
            _ => {}
        }
    }
    let mut root = Plist::from_reader_xml(profile).context("reading the finished profile")?;
    // Name and description of the profile stay as they are; only the payloads are filled in.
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

/// Simple JSON values as plist; lists only of texts and numbers.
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
        Encode::Subject => {
            let parts = value.into_array().unwrap_or_default();
            let names = parts.iter().filter_map(Plist::as_string).map(|part| {
                // Only an entry that is a placeholder as a whole can lack the name.
                let (name, value) = part.split_once('=').unwrap_or(("CN", part));
                Plist::Array(vec![Plist::Array(vec![name.into(), value.into()])])
            });
            Plist::Array(names.collect())
        }
    }
}

/// Sets a value under a path such as `IKEv2.RemoteAddress`. The segment `0` stands for the
/// only entry of a list (`APNs.0.Name`).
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

/// Unix seconds (UTC, midnight) of a day written as YYYY-MM-DD.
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
    // Days since 1970-01-01 (Howard Hinnant, days_from_civil).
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
    fn days() {
        assert_eq!(day_to_unix("2026-12-29"), Some(1_798_502_400));
        assert_eq!(day_to_unix("2000-02-29"), Some(951_782_400));
        for bad in ["2026-02-29", "2026-13-01", "26-1-1", "2026-12-29T00", ""] {
            assert_eq!(day_to_unix(bad), None, "{bad}");
        }
    }

    #[test]
    fn paths() {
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
