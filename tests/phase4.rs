//! Phase 4: rohe Payloads, Import, Versionsvergleich und Varianten je Person.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use common::*;
use mopo::users::Role;
use plist::Value as Plist;
use serde_json::{Value, json};

const RAW: &str = r#"<dict>
  <key>PayloadType</key><string>com.example.eigen</string>
  <key>PayloadIdentifier</key><string>wird.ersetzt</string>
  <key>PayloadUUID</key><string>wird-ersetzt</string>
  <key>Server</key><string>eigen.example.org</string>
  <key>Kennwort</key><string>roh-geheim</string>
  <key>Liste</key><array><integer>1</integer><integer>2</integer></array>
</dict>"#;

async fn text(portal: &Portal, path: &str) -> (StatusCode, String) {
    let (status, bytes) = portal
        .raw(Method::GET, path, Some(&portal.admin), None)
        .await;
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn roher_payload() {
    let portal = setup().await;
    let id = portal.new_profile("Roh").await;
    let path = format!("/api/profiles/{id}");
    let raw = |xml: &str| json!({ "kind": "raw", "fields": { "name": "Eigenes" }, "secrets": { "xml": xml } });

    for bad in [
        "<dict><key>PayloadType</key><string>x</string>".to_owned() + &" ".repeat(20),
        "<dict><key>Server</key><string>ohne Typ, aber lang genug</string></dict>".to_owned(),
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
    assert_eq!(payload["title"], "Eigener Payload (XML): Eigenes");
    assert_eq!(payload["fields"]["payload_type"], "com.example.eigen");
    let payload_id = payload["id"].as_i64().unwrap();

    // Der Inhalt ist geheim: weder Schnittstelle noch Vorschau geben ihn heraus.
    for p in [path.clone(), format!("{path}/preview")] {
        let (_, body) = text(&portal, &p).await;
        assert!(
            !body.contains("roh-geheim") && !body.contains("eigen.example.org"),
            "{p}"
        );
    }

    // Umbenennen ohne neues XML behält Inhalt und Art.
    let renamed = portal
        .ok(
            Method::PUT,
            &format!("{path}/payloads/{payload_id}"),
            Some(json!({ "fields": { "name": "Umbenannt", "payload_type": "com.example.eigen" } })),
        )
        .await;
    assert_eq!(
        renamed["payloads"][0]["title"],
        "Eigener Payload (XML): Umbenannt"
    );

    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let profile = portal.download(id, 1).await;
    let dict = first_payload(&profile);
    assert_eq!(dict["Kennwort"].as_string(), Some("roh-geheim"));
    assert_eq!(dict["Liste"].as_array().unwrap().len(), 2);
    assert_eq!(dict["PayloadType"].as_string(), Some("com.example.eigen"));
    // Die Kennungen setzt Mopo, damit eine neue Version die alte ersetzt.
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

/// Importiert die beiden Sollstände, veröffentlicht sie und vergleicht das Ergebnis mit dem Original:
/// Kein Schlüssel und kein Wert darf verloren gehen, auch kein Passwort.
#[tokio::test]
async fn import_verliert_nichts() {
    let portal = setup().await;
    for (file, expected_raw) in [("alle-arten", 0), ("neue-arten", 0)] {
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
            "{file}: unerwartet roh übernommen: {raw:?}"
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

    // Zweiter Import derselben Datei: Kennung und UUIDs sind vergeben, das Profil bekommt eigene.
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/alle-arten.mobileconfig"
    ))
    .unwrap();
    let body = json!({ "file": { "name": "x.mobileconfig", "data": STANDARD.encode(&bytes) } });
    let again = portal
        .ok(Method::POST, "/api/profiles/import", Some(body))
        .await;
    assert_eq!(again["kept_identity"], false);

    // Unbekanntes bleibt unverändert als XML; ein signiertes Profil wird ausgepackt.
    let unknown = format!(
        "\x30\x01binaer davor<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>PayloadType</key><string>Configuration</string>\
         <key>PayloadDisplayName</key><string>Fremd</string><key>PayloadContent</key><array>{RAW}\
         <dict><key>PayloadType</key><string>com.apple.airprint</string><key>AirPrint</key><array>\
         <dict><key>IPAddress</key><string>192.0.2.1</string><key>ResourcePath</key><string>/a</string></dict>\
         <dict><key>IPAddress</key><string>192.0.2.2</string><key>ResourcePath</key><string>/b</string></dict></array></dict>\
         </array></dict></plist>binär danach"
    );
    let body =
        json!({ "file": { "name": "fremd.mobileconfig", "data": STANDARD.encode(unknown) } });
    let result = portal
        .ok(Method::POST, "/api/profiles/import", Some(body))
        .await;
    // Zwei Drucker passen nicht ins Formular (dort ist es einer); auch das bleibt roh und vollständig.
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
        content[0].as_dictionary().unwrap()["Kennwort"].as_string(),
        Some("roh-geheim")
    );
    assert_eq!(
        content[1].as_dictionary().unwrap()["AirPrint"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    for bad in [
        "kein profil",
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
async fn versionsvergleich() {
    let portal = setup().await;
    let id = portal.new_profile("Vergleich").await;
    let path = format!("/api/profiles/{id}");
    let created = portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(mail(PASSWORD)),
        )
        .await;
    let payload_id = created["payloads"][0]["id"].as_i64().unwrap();

    // Vor der ersten Version ist alles neu.
    let first = portal.ok(Method::GET, &format!("{path}/diff"), None).await;
    assert_eq!(first["from"], Value::Null);
    assert_eq!(first["changes"][0]["change"], "added");
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let none = portal.ok(Method::GET, &format!("{path}/diff"), None).await;
    assert_eq!(none["changes"], json!([]));

    // Feld, Passwort und Stammdaten ändern, einen Inhalt ergänzen.
    let mut changed = mail("neues-passwort");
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
            Some(json!({ "name": "Vergleich", "organization": "Beispiel" })),
        )
        .await;
    portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(json!({ "kind": "google", "fields": { "email": "erika@example.com" } })),
        )
        .await;

    let (_, body) = text(&portal, &format!("{path}/diff")).await;
    assert!(!body.contains("neues-passwort") && !body.contains(PASSWORD));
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
            ("Allgemein", "changed"),
            ("Mail-Konto: Privat", "changed"),
            ("Google-Konto: erika@example.com", "added")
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
    assert_eq!(line("Verschlüsselte Verbindung (TLS)")["after"], "Nein");
    assert_eq!(
        line("Passwort"),
        json!({ "label": "Passwort", "before": "gespeichert", "after": "geändert" })
    );

    // Zwischen zwei Versionen: derselbe Vergleich, und ein entfernter Inhalt.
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
        json!([{ "title": "Mail-Konto: Privat", "change": "removed", "lines": [] }])
    );
}

#[tokio::test]
async fn varianten_je_person() {
    let portal = setup().await;
    let id = portal.new_profile("Familien-Mail").await;
    let path = format!("/api/profiles/{id}");
    let account = json!({
        "kind": "mail",
        "fields": {
            "description": "Mail", "name": "{{name}}", "email": "{{benutzer}}@example.org",
            "in_host": "imap.example.org", "in_username": "{{benutzer}}",
            "out_host": "smtp.example.org", "out_username": "{{benutzer}}"
        },
        "secrets": { "in_password": "{{passwort}}" }
    });
    portal
        .ok(Method::POST, &format!("{path}/payloads"), Some(account))
        .await;

    // Ein Platzhalter, den das Profil nicht kennt, verhindert das Veröffentlichen.
    let (status, body) = portal
        .call(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["message"].as_str().unwrap().contains("Platzhalter {{"),
        "{body}"
    );

    let variables = json!({ "variables": [
        { "key": "name", "label": "Name" },
        { "key": "benutzer", "label": "Benutzername" },
        { "key": "passwort", "label": "Passwort", "secret": true }
    ] });
    for bad in [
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

    let person = |name: &str, user: &str, pw: Value| json!({ "name": name, "values": { "name": name, "benutzer": user, "fremd": "x" }, "secrets": { "passwort": pw } });
    let with_erika = portal
        .ok(
            Method::POST,
            &format!("{path}/variants"),
            Some(person("Erika", "erika", json!("erika-geheim"))),
        )
        .await;
    let erika = with_erika["variants"][0]["id"].as_i64().unwrap();
    assert_eq!(with_erika["variants"][0]["complete"], true);
    assert_eq!(
        with_erika["variants"][0]["values"],
        json!({ "name": "Erika", "benutzer": "erika" })
    );
    let with_max = portal
        .ok(
            Method::POST,
            &format!("{path}/variants"),
            Some(person("Max", "max", Value::Null)),
        )
        .await;
    let max = with_max["variants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "Max")
        .unwrap()
        .clone();
    assert_eq!(max["complete"], false);
    let max = max["id"].as_i64().unwrap();
    let (status, _) = portal
        .call(
            Method::POST,
            &format!("{path}/variants"),
            Some(person("Erika", "x", Value::Null)),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Kein geheimer Wert verlässt den Dienst über die Schnittstelle.
    let (_, detail) = text(&portal, &path).await;
    assert!(!detail.contains("erika-geheim"));

    // Ohne Person gibt es die Datei nicht; mit Person sind ihre Werte eingesetzt.
    let (status, _) = text(&portal, &format!("{path}/versions/1/download")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, file) = text(
        &portal,
        &format!("{path}/versions/1/download?variant={erika}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "<string>erika@example.org</string>",
        "<string>erika-geheim</string>",
        "<string>Erika</string>",
    ] {
        assert!(file.contains(expected), "{expected} fehlt");
    }
    assert!(!file.contains("{{"));
    // Unvollständige Werte: verständliche Absage statt eines halben Profils.
    let (status, body) = text(
        &portal,
        &format!("{path}/versions/1/download?variant={max}"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.contains("Max") && body.contains("Passwort"), "{body}");

    // Ein Link gehört zu einer Person.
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
            Some(link(json!(max))),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let created = portal
        .ok(
            Method::POST,
            &format!("{path}/links"),
            Some(link(json!(erika))),
        )
        .await;
    assert_eq!(created["link"]["person"], "Erika");
    let page = created["url"]
        .as_str()
        .unwrap()
        .strip_prefix(ORIGIN)
        .unwrap()
        .to_owned();
    let (status, bytes) = portal.raw(Method::GET, &page, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("Für Erika"));
    let (status, bytes) = portal
        .raw(
            Method::GET,
            &format!("{page}/profil.mobileconfig"),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("erika-geheim"));

    // Ein neuer Wert gilt sofort, ohne neue Version.
    portal
        .ok(
            Method::PUT,
            &format!("{path}/variants/{erika}"),
            Some(person("Erika", "erika", json!("ganz-neu"))),
        )
        .await;
    let (_, bytes) = portal
        .raw(
            Method::GET,
            &format!("{page}/profil.mobileconfig"),
            None,
            None,
        )
        .await;
    let file = String::from_utf8_lossy(&bytes);
    assert!(file.contains("ganz-neu") && !file.contains("erika-geheim"));

    // Leser: laden nur, wenn ihnen eine Person zugeordnet ist.
    let reader = login_as(&portal.pool, "leserin", Role::Reader).await;
    let (reader_id,): (i64,) = sqlx::query_as("SELECT id FROM users WHERE subject = 'leserin'")
        .fetch_one(&portal.pool)
        .await
        .unwrap();
    let shared = || async {
        let (_, bytes) = portal
            .raw(Method::GET, "/api/shared", Some(&reader), None)
            .await;
        serde_json::from_slice::<Value>(&bytes).unwrap()
    };
    portal
        .ok(
            Method::PUT,
            &format!("{path}/grants"),
            Some(json!({ "user_ids": [reader_id] })),
        )
        .await;
    assert_eq!(shared().await[0]["loadable"], false);
    let (status, _) = portal
        .raw(
            Method::GET,
            &format!("/api/shared/{id}/download"),
            Some(&reader),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let mut map = serde_json::Map::new();
    map.insert(reader_id.to_string(), json!(erika));
    let grants = portal
        .ok(
            Method::PUT,
            &format!("{path}/grants"),
            Some(json!({ "user_ids": [reader_id], "variants": map })),
        )
        .await;
    assert_eq!(grants[0]["variant_id"], erika);
    assert_eq!(shared().await[0]["loadable"], true);
    let (status, bytes) = portal
        .raw(
            Method::GET,
            &format!("/api/shared/{id}/download"),
            Some(&reader),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&bytes).contains("ganz-neu"));

    // Mit der Person verschwinden ihr Link und ihre Werte; die Freigabe verliert nur die Zuordnung.
    portal
        .ok(Method::DELETE, &format!("{path}/variants/{erika}"), None)
        .await;
    let (status, _) = portal.raw(Method::GET, &page, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(shared().await[0]["loadable"], false);
    let (left,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM variant_secrets")
        .fetch_one(&portal.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);

    // Eine Kopie behält die Platzhalter, aber nicht die Personen.
    let copy = portal
        .ok(Method::POST, &format!("{path}/duplicate"), None)
        .await;
    assert_eq!(copy["variables"].as_array().unwrap().len(), 3);
    assert_eq!(copy["variants"], json!([]));

    // Ein entfernter Platzhalter nimmt seine Werte mit.
    portal
        .ok(
            Method::PUT,
            &format!("{path}/variables"),
            Some(json!({ "variables": [{ "key": "name", "label": "Name" }] })),
        )
        .await;
    let after = portal.ok(Method::GET, &path, None).await;
    assert_eq!(after["variants"][0]["values"], json!({ "name": "Max" }));
}
