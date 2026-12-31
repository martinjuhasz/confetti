//! Settings that iOS takes as declarations (JSON) instead of as a payload of their own.
//!
//! A `com.apple.declarations` payload carries them without MDM. conf:etti writes one configuration and
//! the activation that switches it on into each such payload.

use std::{borrow::Cow, collections::HashMap};

use plist::{Dictionary, Value as Plist};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::payloads;

pub const PAYLOAD_TYPE: &str = "com.apple.declarations";
/// Every configuration type starts like this.
pub const CONFIGURATION: &str = "com.apple.configuration.";
const ACTIVATION: &str = "com.apple.activation.simple";

/// Names the revision of a declaration. The device applies a declaration again only when this changes,
/// so it is derived from the content.
fn server_token(payload: &Value) -> String {
    let digest = Sha256::digest(payload.to_string().as_bytes());
    digest.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn declaration(kind: &str, identifier: &str, payload: Value) -> Value {
    json!({
        "Type": kind,
        "Identifier": identifier,
        "ServerToken": server_token(&payload),
        "Payload": payload,
    })
}

/// The content of the `Declarations` key. For the preview (`readable`) the JSON stays text.
pub fn wrap(kind: &str, uuid: &str, payload: Dictionary, readable: bool) -> Plist {
    let identifier = format!("{uuid}.configuration");
    let declarations = [
        declaration(
            ACTIVATION,
            &format!("{uuid}.activation"),
            json!({ "StandardConfigurations": [&identifier] }),
        ),
        declaration(kind, &identifier, to_json(&Plist::Dictionary(payload))),
    ];
    Plist::Array(
        declarations
            .iter()
            .map(|d| match readable {
                true => Plist::String(format!("{d:#}")),
                false => Plist::Data(d.to_string().into_bytes()),
            })
            .collect(),
    )
}

/// Turns a payload with a single, unconditionally active configuration into a flat one: the keys of the
/// configuration, with its type as `PayloadType`. Everything else is returned as it is.
pub fn unwrap(dict: &Dictionary) -> Cow<'_, Dictionary> {
    flatten(dict).map_or(Cow::Borrowed(dict), Cow::Owned)
}

fn flatten(dict: &Dictionary) -> Option<Dictionary> {
    if dict.get("PayloadType")?.as_string()? != PAYLOAD_TYPE {
        return None;
    }
    let declarations: Vec<Value> = dict
        .get("Declarations")?
        .as_array()?
        .iter()
        .map(|d| serde_json::from_slice(d.as_data()?).ok())
        .collect::<Option<_>>()?;
    let [a, b] = declarations.as_slice() else {
        return None;
    };
    let (activation, configuration) = if a["Type"] == ACTIVATION {
        (a, b)
    } else {
        (b, a)
    };
    let kind = configuration["Type"].as_str()?;
    if activation["Type"] != ACTIVATION
        || !kind.starts_with(CONFIGURATION)
        || activation["Payload"]
            != json!({ "StandardConfigurations": [&configuration["Identifier"]] })
    {
        return None;
    }
    let mut flat = dict.clone();
    flat.remove("Declarations");
    flat.insert("PayloadType".into(), kind.into());
    for (key, value) in configuration["Payload"].as_object()? {
        flat.insert(key.clone(), from_json(value)?);
    }
    Some(flat)
}

/// Fills placeholders into a declaration. `None` if the data is not a declaration.
/// Going through JSON keeps it valid whatever a value contains.
pub fn fill(data: &str, values: &HashMap<String, String>) -> Option<Vec<u8>> {
    fn walk(value: &mut Value, values: &HashMap<String, String>) {
        match value {
            Value::String(s) => *s = payloads::fill(s, values),
            Value::Array(items) => items.iter_mut().for_each(|v| walk(v, values)),
            Value::Object(map) => map.values_mut().for_each(|v| walk(v, values)),
            _ => {}
        }
    }
    let mut declaration: Map<String, Value> = serde_json::from_str(data).ok()?;
    if !declaration.contains_key("ServerToken") {
        return None;
    }
    let payload = declaration.get_mut("Payload")?;
    walk(payload, values);
    let token = server_token(payload);
    declaration.insert("ServerToken".into(), token.into());
    Some(Value::Object(declaration).to_string().into_bytes())
}

fn to_json(value: &Plist) -> Value {
    match value {
        Plist::Dictionary(dict) => dict
            .iter()
            .map(|(k, v)| (k.clone(), to_json(v)))
            .collect::<Map<_, _>>()
            .into(),
        Plist::Array(items) => items.iter().map(to_json).collect(),
        Plist::Boolean(b) => json!(b),
        Plist::Integer(n) => json!(n.as_signed()),
        Plist::String(s) => json!(s),
        // Declarations of conf:etti hold nothing else.
        _ => Value::Null,
    }
}

fn from_json(value: &Value) -> Option<Plist> {
    Some(match value {
        Value::Null => return None,
        Value::Bool(b) => Plist::Boolean(*b),
        Value::Number(n) => Plist::Integer(n.as_i64()?.into()),
        Value::String(s) => Plist::String(s.clone()),
        Value::Array(items) => Plist::Array(items.iter().map(from_json).collect::<Option<_>>()?),
        Value::Object(map) => Plist::Dictionary(
            map.iter()
                .map(|(k, v)| Some((k.clone(), from_json(v)?)))
                .collect::<Option<_>>()?,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filling_keeps_the_json_valid_and_changes_the_token() {
        let before = declaration(
            "com.apple.configuration.network.dns-settings",
            "id",
            json!({ "VisibleName": "{{name}}" }),
        );
        let filled = |name: &str| -> Value {
            let values = HashMap::from([("name".to_owned(), name.to_owned())]);
            serde_json::from_slice(&fill(&before.to_string(), &values).unwrap()).unwrap()
        };
        let (a, b) = (filled("Robin \"R\" \\ {{name}}"), filled("Kim"));
        assert_eq!(a["Payload"]["VisibleName"], "Robin \"R\" \\ {{name}}");
        assert_ne!(a["ServerToken"], b["ServerToken"]);
        assert_ne!(a["ServerToken"], before["ServerToken"]);
        assert_eq!(a["Identifier"], b["Identifier"]);
        assert_eq!(fill("key {{name}}", &HashMap::new()), None);
    }

    #[test]
    fn only_a_single_unconditional_configuration_is_unwrapped() {
        let kind = "com.apple.configuration.passcode.settings";
        let payload = Dictionary::from_iter([("RequirePasscode", Plist::Boolean(true))]);
        let mut dict = Dictionary::from_iter([("PayloadType", Plist::from(PAYLOAD_TYPE))]);
        dict.insert("Declarations".into(), wrap(kind, "id", payload, false));
        let flat = unwrap(&dict);
        assert_eq!(flat["PayloadType"].as_string(), Some(kind));
        assert_eq!(flat["RequirePasscode"].as_boolean(), Some(true));

        // With a condition it would mean something else.
        let conditional = declaration(
            ACTIVATION,
            "a",
            json!({ "StandardConfigurations": ["id.configuration"], "Predicate": "FALSEPREDICATE" }),
        );
        let items = dict["Declarations"].as_array().unwrap().clone();
        let changed = vec![
            Plist::Data(conditional.to_string().into_bytes()),
            items[1].clone(),
        ];
        dict.insert("Declarations".into(), Plist::Array(changed));
        assert_eq!(unwrap(&dict).as_ref(), &dict);
    }
}
