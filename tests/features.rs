//! Custom (raw) payloads, import, version comparison and variants.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use common::*;
use plist::Value as Plist;
use serde_json::{Value, json};

const RAW: &str = r#"<dict>
  <key>PayloadType</key><string>com.example.custom</string>
  <key>PayloadIdentifier</key><string>will.be.replaced</string>
  <key>PayloadUUID</key><string>will-be-replaced</string>
  <key>Server</key><string>custom.example.org</string>
  <key>Passphrase</key><string>raw-secret</string>
  <key>List</key><array><integer>1</integer><integer>2</integer></array>
</dict>"#;

async fn text(portal: &Portal, path: &str) -> (StatusCode, String) {
    let (status, bytes) = portal
        .raw(Method::GET, path, Some(&portal.admin), None)
        .await;
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn raw_payload() {
    let portal = setup().await;
    let id = portal.new_profile("Raw").await;
    let path = format!("/api/profiles/{id}");
    let raw = |xml: &str| json!({ "kind": "raw", "fields": { "name": "Special" }, "secrets": { "xml": xml } });

    for bad in [
        "<dict><key>PayloadType</key><string>x</string>".to_owned() + &" ".repeat(20),
        "<dict><key>Server</key><string>no type, but long enough</string></dict>".to_owned(),
        "<dict><key>PayloadType</key><string>Configuration</string><key>a</key><string>b</string></dict>".to_owned(),
    ] {
        let (status, body) = portal.call(Method::POST, &format!("{path}/payloads"), Some(raw(&bad))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(body["fields"][0]["field"], "xml");
    }

    let created = portal
        .ok(Method::POST, &format!("{path}/payloads"), Some(raw(RAW)))
        .await;
    let payload = &created["payloads"][0];
    assert_eq!(payload["title"], "Custom payload (XML): Special");
    assert_eq!(payload["fields"]["payload_type"], "com.example.custom");
    let payload_id = payload["id"].as_i64().unwrap();

    // The content is secret: neither the API nor the preview reveals it.
    for p in [path.clone(), format!("{path}/preview")] {
        let (_, body) = text(&portal, &p).await;
        assert!(
            !body.contains("raw-secret") && !body.contains("custom.example.org"),
            "{p}"
        );
    }

    // Renaming without new XML keeps content and type.
    let renamed = portal
        .ok(
            Method::PUT,
            &format!("{path}/payloads/{payload_id}"),
            Some(json!({ "fields": { "name": "Renamed", "payload_type": "com.example.custom" } })),
        )
        .await;
    assert_eq!(
        renamed["payloads"][0]["title"],
        "Custom payload (XML): Renamed"
    );

    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let profile = portal.download(id, 1).await;
    let dict = first_payload(&profile);
    assert_eq!(dict["Passphrase"].as_string(), Some("raw-secret"));
    assert_eq!(dict["List"].as_array().unwrap().len(), 2);
    assert_eq!(dict["PayloadType"].as_string(), Some("com.example.custom"));
    // conf:etti sets the identifiers so that a new version replaces the old one.
    let uuid = created["payloads"][0]["uuid"].as_str().unwrap();
    assert_eq!(dict["PayloadUUID"].as_string(), Some(uuid));
    assert!(
        dict["PayloadIdentifier"]
            .as_string()
            .unwrap()
            .ends_with(uuid)
    );
}

fn leaves(value: &Plist, path: String, out: &mut HashMap<String, Plist>) {
    match value {
        Plist::Dictionary(dict) => {
            for (key, inner) in dict {
                leaves(inner, format!("{path}/{key}"), out);
            }
        }
        Plist::Array(items) => {
            for (i, inner) in items.iter().enumerate() {
                leaves(inner, format!("{path}/{i}"), out);
            }
        }
        other => {
            out.insert(path, other.clone());
        }
    }
}

/// Imports the two golden files, publishes them and compares the result with the original:
/// no key and no value may get lost, not even a password.
#[tokio::test]
async fn import_loses_nothing() {
    let portal = setup().await;
    for (file, expected_raw) in [("all-kinds", 0), ("more-kinds", 0)] {
        let bytes = std::fs::read(format!(
            "{}/tests/golden/{file}.mobileconfig",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let original = plist::from_bytes::<Plist>(&bytes)
            .unwrap()
            .into_dictionary()
            .unwrap();
        let body = json!({ "file": { "name": "x.mobileconfig", "data": STANDARD.encode(&bytes) } });
        let result = portal
            .ok(Method::POST, "/api/profiles/import", Some(body))
            .await;
        let id = result["profile"]["id"].as_i64().unwrap();
        assert_eq!(result["kept_identity"], true);
        assert_eq!(
            result["profile"]["identifier"],
            original["PayloadIdentifier"].as_string().unwrap()
        );
        let raw: Vec<&Value> = result["imported"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["mode"] == "raw")
            .collect();
        assert_eq!(
            raw.len(),
            expected_raw,
            "{file}: unexpectedly imported as raw: {raw:?}"
        );

        portal
            .ok(
                Method::POST,
                &format!("/api/profiles/{id}/publish"),
                Some(json!({})),
            )
            .await;
        let produced = portal.download(id, 1).await;
        let (before, after) = (
            original["PayloadContent"].as_array().unwrap(),
            produced["PayloadContent"].as_array().unwrap(),
        );
        assert_eq!(before.len(), after.len());
        for (old, new) in before.iter().zip(after) {
            let (mut a, mut b) = (HashMap::new(), HashMap::new());
            leaves(old, String::new(), &mut a);
            leaves(new, String::new(), &mut b);
            for (path, value) in &a {
                if ["/PayloadIdentifier", "/PayloadDisplayName"].contains(&path.as_str()) {
                    continue;
                }
                assert_eq!(
                    b.get(path),
                    Some(value),
                    "{file}: {path} in {:?}",
                    old.as_dictionary().unwrap()["PayloadType"]
                );
            }
        }
        assert_eq!(
            produced.contains_key("ConsentText"),
            original.contains_key("ConsentText")
        );
    }

    // Second import of the same file: identifier and UUIDs are taken, the profile gets its own.
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/all-kinds.mobileconfig"
    ))
    .unwrap();
    let body = json!({ "file": { "name": "x.mobileconfig", "data": STANDARD.encode(&bytes) } });
    let again = portal
        .ok(Method::POST, "/api/profiles/import", Some(body))
        .await;
    assert_eq!(again["kept_identity"], false);

    // Unknown payloads stay unchanged as XML; a signed profile is unwrapped.
    let unknown = format!(
        "\x30\x01binary before<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>PayloadType</key><string>Configuration</string>\
         <key>PayloadDisplayName</key><string>Foreign</string><key>PayloadContent</key><array>{RAW}\
         <dict><key>PayloadType</key><string>com.apple.airprint</string><key>AirPrint</key><array>\
         <dict><key>IPAddress</key><string>192.0.2.1</string><key>ResourcePath</key><string>/a</string></dict>\
         <dict><key>IPAddress</key><string>192.0.2.2</string><key>ResourcePath</key><string>/b</string></dict></array></dict>\
         </array></dict></plist>binary after"
    );
    let body =
        json!({ "file": { "name": "foreign.mobileconfig", "data": STANDARD.encode(unknown) } });
    let result = portal
        .ok(Method::POST, "/api/profiles/import", Some(body))
        .await;
    // Two printers do not fit the form (it has one); that stays raw and complete as well.
    assert_eq!(result["imported"][0]["mode"], "raw");
    assert_eq!(result["imported"][1]["mode"], "raw");
    let id = result["profile"]["id"].as_i64().unwrap();
    portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{id}/publish"),
            Some(json!({})),
        )
        .await;
    let produced = portal.download(id, 1).await;
    let content = produced["PayloadContent"].as_array().unwrap();
    assert_eq!(
        content[0].as_dictionary().unwrap()["Passphrase"].as_string(),
        Some("raw-secret")
    );
    assert_eq!(
        content[1].as_dictionary().unwrap()["AirPrint"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    for bad in [
        "not a profile",
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>PayloadType</key><string>x</string></dict></plist>",
    ] {
        let body = json!({ "file": { "name": "x", "data": STANDARD.encode(bad) } });
        let (status, _) = portal
            .call(Method::POST, "/api/profiles/import", Some(body))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn version_comparison() {
    let portal = setup().await;
    let id = portal.new_profile("Comparison").await;
    let path = format!("/api/profiles/{id}");
    let created = portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(mail(PASSWORD)),
        )
        .await;
    let payload_id = created["payloads"][0]["id"].as_i64().unwrap();

    // Before the first version everything is new.
    let first = portal.ok(Method::GET, &format!("{path}/diff"), None).await;
    assert_eq!(first["from"], Value::Null);
    assert_eq!(first["changes"][0]["change"], "added");
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let none = portal.ok(Method::GET, &format!("{path}/diff"), None).await;
    assert_eq!(none["changes"], json!([]));

    // Change a field, the password and the general settings, add a payload.
    let mut changed = mail("new-password");
    changed["fields"]["in_host"] = json!("mail.example.org");
    changed["fields"]["in_ssl"] = json!(false);
    portal
        .ok(
            Method::PUT,
            &format!("{path}/payloads/{payload_id}"),
            Some(changed),
        )
        .await;
    portal
        .ok(
            Method::PUT,
            &path,
            Some(json!({ "name": "Comparison", "organization": "Example" })),
        )
        .await;
    portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(json!({ "kind": "google", "fields": { "email": "robin@example.com" } })),
        )
        .await;

    let (_, body) = text(&portal, &format!("{path}/diff")).await;
    assert!(!body.contains("new-password") && !body.contains(PASSWORD));
    let diff: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(diff["from"], 1);
    let changes = diff["changes"].as_array().unwrap();
    let titles: Vec<(&str, &str)> = changes
        .iter()
        .map(|c| (c["title"].as_str().unwrap(), c["change"].as_str().unwrap()))
        .collect();
    assert_eq!(
        titles,
        [
            ("General", "changed"),
            ("Mail account: Private", "changed"),
            ("Google account: robin@example.com", "added")
        ]
    );
    let line = |label: &str| {
        changes[1]["lines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["label"] == label)
            .cloned()
            .unwrap()
    };
    assert_eq!(
        line("Server"),
        json!({ "label": "Server", "before": "imap.example.org", "after": "mail.example.org" })
    );
    assert_eq!(line("Encrypted connection (TLS)")["after"], "No");
    assert_eq!(
        line("Password"),
        json!({ "label": "Password", "before": "stored", "after": "changed" })
    );

    // Between two versions: the same comparison, and a removed payload.
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    portal
        .ok(
            Method::DELETE,
            &format!("{path}/payloads/{payload_id}"),
            None,
        )
        .await;
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let two = portal
        .ok(Method::GET, &format!("{path}/diff?to=2"), None)
        .await;
    assert_eq!(
        (
            two["from"].as_i64(),
            two["changes"].as_array().unwrap().len()
        ),
        (Some(1), 3)
    );
    let three = portal
        .ok(Method::GET, &format!("{path}/diff?from=2&to=3"), None)
        .await;
    assert_eq!(
        three["changes"],
        json!([{ "title": "Mail account: Private", "change": "removed", "lines": [] }])
    );
}

#[tokio::test]
async fn variants() {
    let portal = setup().await;
    let id = portal.new_profile("Family mail").await;
    let path = format!("/api/profiles/{id}");
    let account = json!({
        "kind": "mail",
        "fields": {
            "description": "Mail", "name": "{{name}}", "email": "{{user}}@example.org",
            "in_host": "imap.example.org", "in_username": "{{user}}",
            "out_host": "smtp.example.org", "out_username": "{{user}}"
        },
        "secrets": { "in_password": "{{password}}" }
    });
    portal
        .ok(Method::POST, &format!("{path}/payloads"), Some(account))
        .await;

    // A placeholder the profile does not know prevents publishing.
    let (status, body) = portal
        .call(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["message"].as_str().unwrap().contains("placeholder {{"),
        "{body}"
    );

    let variables = json!({ "variables": [
        { "key": "name", "label": "Name" },
        { "key": "user", "label": "User name" },
        { "key": "password", "label": "Password", "secret": true }
    ] });
    for bad in [
        // Deliberately an uppercase letter and a non-ASCII one: neither is allowed in a key.
        json!([{ "key": "Groß", "label": "x" }]),
        json!([{ "key": "a", "label": "x" }, { "key": "a", "label": "y" }]),
    ] {
        let (status, _) = portal
            .call(
                Method::PUT,
                &format!("{path}/variables"),
                Some(json!({ "variables": bad })),
            )
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    portal
        .ok(Method::PUT, &format!("{path}/variables"), Some(variables))
        .await;
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;

    let values_of = |name: &str, user: &str, pw: Value| json!({ "name": name, "values": { "name": name, "user": user, "unknown": "x" }, "secrets": { "password": pw } });
    let with_robin = portal
        .ok(
            Method::POST,
            &format!("{path}/variants"),
            Some(values_of("Robin", "robin", json!("robin-secret"))),
        )
        .await;
    let robin = with_robin["variants"][0]["id"].as_i64().unwrap();
    assert_eq!(with_robin["variants"][0]["complete"], true);
    assert_eq!(
        with_robin["variants"][0]["values"],
        json!({ "name": "Robin", "user": "robin" })
    );
    let with_kim = portal
        .ok(
            Method::POST,
            &format!("{path}/variants"),
            Some(values_of("Kim", "kim", Value::Null)),
        )
        .await;
    let kim = with_kim["variants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "Kim")
        .unwrap()
        .clone();
    assert_eq!(kim["complete"], false);
    let kim = kim["id"].as_i64().unwrap();
    let (status, _) = portal
        .call(
            Method::POST,
            &format!("{path}/variants"),
            Some(values_of("Robin", "x", Value::Null)),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // No secret value leaves the service through the API.
    let (_, detail) = text(&portal, &path).await;
    assert!(!detail.contains("robin-secret"));

    // Without a variant there is no file; with a variant its values are filled in.
    let (status, _) = text(&portal, &format!("{path}/versions/1/download")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, file) = text(
        &portal,
        &format!("{path}/versions/1/download?variant={robin}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "<string>robin@example.org</string>",
        "<string>robin-secret</string>",
        "<string>Robin</string>",
    ] {
        assert!(file.contains(expected), "{expected} is missing");
    }
    assert!(!file.contains("{{"));
    // Incomplete values: an understandable refusal instead of half a profile.
    let (status, body) = text(
        &portal,
        &format!("{path}/versions/1/download?variant={kim}"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.contains("Kim") && body.contains("Password"), "{body}");

    // A link belongs to a variant.
    let link = |variant: Value| json!({ "label": "iPhone", "hours": 24, "variant_id": variant });
    let (status, body) = portal
        .call(
            Method::POST,
            &format!("{path}/links"),
            Some(link(Value::Null)),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"][0]["field"], "variant_id");
    let (status, _) = portal
        .call(
            Method::POST,
            &format!("{path}/links"),
            Some(link(json!(kim))),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let created = portal
        .ok(
            Method::POST,
            &format!("{path}/links"),
            Some(link(json!(robin))),
        )
        .await;
    assert_eq!(created["link"]["variant"], "Robin");

    // The list says what a profile holds, so that an overview needs no second request per profile.
    let listed = portal.ok(Method::GET, "/api/profiles", None).await;
    assert_eq!(listed[0]["kinds"], json!(["mail"]));
    assert_eq!(listed[0]["variant_count"], 2);
    assert_eq!(listed[0]["link_count"], 1);
    // A payload names the placeholders it uses, also the one that sits in its password.
    let detail = portal.ok(Method::GET, &path, None).await;
    let mut used: Vec<&str> = detail["payloads"][0]["placeholders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|key| key.as_str().unwrap())
        .collect();
    used.sort_unstable();
    assert_eq!(used, ["name", "password", "user"]);
    for kind in portal
        .ok(Method::GET, "/api/payload-kinds", None)
        .await
        .as_array()
        .unwrap()
    {
        let group = kind["group"].as_str().unwrap();
        assert!(
            ["accounts", "network", "certificates", "device", "other"].contains(&group),
            "{group}"
        );
    }
    let page = created["url"]
        .as_str()
        .unwrap()
        .strip_prefix(ORIGIN)
        .unwrap()
        .to_owned();
    let (status, bytes) = portal.raw(Method::GET, &page, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("Robin · Version 1"));
    let (status, bytes) = portal
        .raw(
            Method::GET,
            &format!("{page}/profile.mobileconfig"),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("robin-secret"));

    // A new value applies at once, without a new version.
    portal
        .ok(
            Method::PUT,
            &format!("{path}/variants/{robin}"),
            Some(values_of("Robin", "robin", json!("brand-new"))),
        )
        .await;
    let (_, bytes) = portal
        .raw(
            Method::GET,
            &format!("{page}/profile.mobileconfig"),
            None,
            None,
        )
        .await;
    let file = String::from_utf8_lossy(&bytes);
    assert!(file.contains("brand-new") && !file.contains("robin-secret"));

    // With the variant, its link and its values disappear.
    portal
        .ok(Method::DELETE, &format!("{path}/variants/{robin}"), None)
        .await;
    let (status, _) = portal.raw(Method::GET, &page, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (left,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM variant_secrets")
        .fetch_one(&portal.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);

    // A copy keeps the placeholders but not the variants.
    let copy = portal
        .ok(Method::POST, &format!("{path}/duplicate"), None)
        .await;
    assert_eq!(copy["variables"].as_array().unwrap().len(), 3);
    assert_eq!(copy["variants"], json!([]));

    // A removed placeholder takes its values with it.
    portal
        .ok(
            Method::PUT,
            &format!("{path}/variables"),
            Some(json!({ "variables": [{ "key": "name", "label": "Name" }] })),
        )
        .await;
    let after = portal.ok(Method::GET, &path, None).await;
    assert_eq!(after["variants"][0]["values"], json!({ "name": "Kim" }));
}

/// The two runs of the guide (`docs/API.md`), with the bodies as printed there.
#[tokio::test]
async fn the_runs_of_the_guide_work() {
    let portal = setup().await;

    // A complete run: the payload is created without its password, a person adds it later.
    let id = portal.new_profile("Home Wi-Fi").await;
    let path = format!("/api/profiles/{id}");
    let wifi = json!({ "kind": "wifi", "fields": { "ssid": "Example Net", "encryption": "WPA2" } });
    let profile = portal
        .ok(Method::POST, &format!("{path}/payloads"), Some(wifi))
        .await;
    let payload = profile["payloads"][0]["id"].as_i64().unwrap();
    // Nothing stops a profile from being published without the password: the list of secrets tells.
    assert_eq!(profile["payloads"][0]["secrets"], json!([]));
    let fields = profile["payloads"][0]["fields"].clone();
    let profile = portal
        .ok(
            Method::PUT,
            &format!("{path}/payloads/{payload}"),
            Some(json!({ "fields": fields, "secrets": { "password": PASSWORD } })),
        )
        .await;
    assert_eq!(profile["payloads"][0]["secrets"], json!(["password"]));
    let publish = json!({ "note": "first version" });
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(publish))
        .await;
    let link = json!({ "label": "Robin’s iPhone", "hours": 24 });
    let created = portal
        .ok(Method::POST, &format!("{path}/links"), Some(link))
        .await;
    assert!(created["url"].as_str().unwrap().starts_with(ORIGIN));

    // One profile for several people.
    let id = portal.new_profile("Calendar").await;
    let path = format!("/api/profiles/{id}");
    let variables = json!({"variables": [
        { "key": "email",    "label": "E-mail address", "secret": false },
        { "key": "password", "label": "Password",       "secret": true }
    ]});
    portal
        .ok(Method::PUT, &format!("{path}/variables"), Some(variables))
        .await;
    let caldav = json!({
        "kind": "caldav",
        "fields": { "description": "Calendar", "host": "cal.example.org", "username": "{{email}}" },
        "secrets": { "password": "{{password}}" }
    });
    portal
        .ok(Method::POST, &format!("{path}/payloads"), Some(caldav))
        .await;
    let variant = json!({ "name": "Robin", "values": { "email": "robin@example.org" } });
    let profile = portal
        .ok(Method::POST, &format!("{path}/variants"), Some(variant))
        .await;
    assert_eq!(profile["variants"][0]["complete"], false);
    let variant_id = profile["variants"][0]["id"].as_i64().unwrap();
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let link = json!({ "label": "Robin", "hours": 24, "variant_id": variant_id });
    // A link needs a complete variant: the secret value is still missing.
    let (status, body) = portal
        .call(Method::POST, &format!("{path}/links"), Some(link.clone()))
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    portal
        .ok(
            Method::PUT,
            &format!("{path}/variants/{variant_id}"),
            Some(json!({ "name": "Robin", "values": { "email": "robin@example.org" }, "secrets": { "password": PASSWORD } })),
        )
        .await;
    let created = portal
        .ok(Method::POST, &format!("{path}/links"), Some(link))
        .await;
    let file = created["url"].as_str().unwrap().replace(ORIGIN, "") + "/profile.mobileconfig";
    let (status, bytes) = portal.raw(Method::GET, &file, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains(PASSWORD));
}

/// Placeholders inside a declaration: the JSON stays valid, and the device notices the change by the token.
#[tokio::test]
async fn variants_of_a_declaration() {
    let portal = setup().await;
    let id = portal.new_profile("DNS").await;
    let path = format!("/api/profiles/{id}");
    let payload = json!({ "kind": "dns", "fields": {
        "name": "DNS of {{name}}", "protocol": "HTTPS", "server_url": "https://dns.example.org/{{name}}"
    } });
    portal
        .ok(Method::POST, &format!("{path}/payloads"), Some(payload))
        .await;
    let variables = json!({ "variables": [{ "key": "name", "label": "Name" }] });
    portal
        .ok(Method::PUT, &format!("{path}/variables"), Some(variables))
        .await;
    let mut variants = Vec::new();
    for name in ["Robin \"R\"", "Kim"] {
        let body = json!({ "name": name, "values": { "name": name } });
        let created = portal
            .ok(Method::POST, &format!("{path}/variants"), Some(body))
            .await;
        let list = created["variants"].as_array().unwrap();
        let variant = list.iter().find(|v| v["name"] == name).unwrap();
        variants.push(variant["id"].as_i64().unwrap());
    }

    // The preview shows the declaration as text.
    let preview = portal
        .ok(Method::GET, &format!("{path}/preview"), None)
        .await;
    assert!(preview.to_string().contains("network.dns-settings"));

    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let mut tokens = Vec::new();
    for (variant, name) in variants.iter().zip(["Robin \"R\"", "Kim"]) {
        let (status, file) = text(
            &portal,
            &format!("{path}/versions/1/download?variant={variant}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{file}");
        let profile = plist::from_bytes::<Plist>(file.as_bytes()).unwrap();
        let payload = &profile.as_dictionary().unwrap()["PayloadContent"]
            .as_array()
            .unwrap()[0];
        let declarations = payload.as_dictionary().unwrap()["Declarations"]
            .as_array()
            .unwrap();
        let settings: Value = serde_json::from_slice(declarations[1].as_data().unwrap()).unwrap();
        assert_eq!(settings["Payload"]["VisibleName"], format!("DNS of {name}"));
        tokens.push(settings["ServerToken"].clone());
    }
    assert_ne!(tokens[0], tokens[1]);
}
