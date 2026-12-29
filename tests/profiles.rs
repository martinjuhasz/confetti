//! Profile über die echte Router-Kette: Rechte, Geheimnisse, Versionen, Erzeugung.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use common::*;
use mopo::{
    render::{PayloadData, Secrets, Snapshot, Stamp, render},
    users::Role,
};
use serde_json::{Value, json};

#[tokio::test]
async fn nur_admins() {
    let portal = setup().await;
    let id = portal.new_profile("Geheim").await;
    let reader = login_as(&portal.pool, "leser", Role::Reader).await;
    let paths = [
        (Method::GET, "/api/profiles".to_owned()),
        (Method::GET, "/api/payload-kinds".to_owned()),
        (Method::POST, "/api/profiles".to_owned()),
        (Method::GET, format!("/api/profiles/{id}")),
        (Method::PUT, format!("/api/profiles/{id}")),
        (Method::DELETE, format!("/api/profiles/{id}")),
        (Method::POST, format!("/api/profiles/{id}/payloads")),
        (Method::POST, format!("/api/profiles/{id}/publish")),
        (Method::POST, format!("/api/profiles/{id}/duplicate")),
        (Method::GET, format!("/api/profiles/{id}/preview")),
        (
            Method::GET,
            format!("/api/profiles/{id}/versions/1/download"),
        ),
        (
            Method::GET,
            format!("/api/profiles/{id}/versions/1/preview"),
        ),
    ];
    for (method, path) in paths {
        let (status, _) = portal
            .raw(
                method.clone(),
                &path,
                Some(&reader),
                Some(json!({ "name": "x" })),
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "Leser {method} {path}");
        let (status, _) = portal
            .raw(method.clone(), &path, None, Some(json!({ "name": "x" })))
            .await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "ohne Sitzung {method} {path}"
        );
    }
}

#[tokio::test]
async fn passwort_verlaesst_den_dienst_nur_im_fertigen_profil() {
    let portal = setup().await;
    let id = portal.new_profile("Mail").await;
    let path = format!("/api/profiles/{id}");

    let created = portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(mail(PASSWORD)),
        )
        .await;
    assert_eq!(created["payloads"][0]["secrets"], json!(["in_password"]));
    assert_eq!(created["payloads"][0]["title"], "Mail-Konto: Privat");

    // Keine Antwort der Schnittstelle enthält das Passwort, auch die Vorschau nicht.
    for p in [
        "/api/profiles".to_owned(),
        path.clone(),
        format!("{path}/preview"),
    ] {
        let (_, bytes) = portal.raw(Method::GET, &p, Some(&portal.admin), None).await;
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains(PASSWORD), "{p} enthält das Passwort");
    }
    let preview = portal
        .ok(Method::GET, &format!("{path}/preview"), None)
        .await;
    assert!(
        preview["xml"]
            .as_str()
            .unwrap()
            .contains("<key>IncomingPassword</key>\n\t\t\t<string>••••••••</string>")
    );

    // In der Datenbank steht es nirgends im Klartext.
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let needle = PASSWORD.as_bytes();
    let mut blobs: Vec<(Vec<u8>,)> = sqlx::query_as(
        "SELECT sealed FROM payload_secrets UNION ALL SELECT sealed FROM profile_versions",
    )
    .fetch_all(&portal.pool)
    .await
    .unwrap();
    let texts: Vec<(String,)> = sqlx::query_as(
        "SELECT fields FROM payloads UNION ALL SELECT snapshot FROM profile_versions",
    )
    .fetch_all(&portal.pool)
    .await
    .unwrap();
    blobs.extend(texts.into_iter().map(|(t,)| (t.into_bytes(),)));
    assert_eq!(blobs.len(), 4);
    for (blob,) in blobs {
        assert!(!blob.windows(needle.len()).any(|w| w == needle));
    }

    // Im ausgelieferten Profil steht es.
    let profile = portal.download(id, 1).await;
    let payload = first_payload(&profile);
    assert_eq!(
        payload["PayloadType"].as_string(),
        Some("com.apple.mail.managed")
    );
    assert_eq!(payload["IncomingPassword"].as_string(), Some(PASSWORD));
    assert_eq!(
        payload["IncomingMailServerHostName"].as_string(),
        Some("imap.example.org")
    );
    assert_eq!(
        payload["IncomingMailServerPortNumber"].as_signed_integer(),
        Some(993)
    );
    assert_eq!(
        payload["OutgoingPasswordSameAsIncomingPassword"].as_boolean(),
        Some(true)
    );
    assert!(!payload.contains_key("OutgoingPassword"));
}

#[tokio::test]
async fn versionen_sind_unveraenderlich_und_ersetzen_einander() {
    let portal = setup().await;
    let id = portal.new_profile("Mail").await;
    let path = format!("/api/profiles/{id}");

    let (status, body) = portal
        .call(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (StatusCode::CONFLICT, Some("conflict"))
    );

    let detail = portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(mail(PASSWORD)),
        )
        .await;
    let payload_id = detail["payloads"][0]["id"].as_i64().unwrap();
    assert_eq!(detail["draft_dirty"], true);

    let published = portal
        .ok(
            Method::POST,
            &format!("{path}/publish"),
            Some(json!({ "note": "erste" })),
        )
        .await;
    assert_eq!(published["latest_version"], 1);
    assert_eq!(published["draft_dirty"], false);
    assert_eq!(published["versions"][0]["note"], "erste");
    assert_eq!(published["versions"][0]["published_by"], "admin");

    // Ohne Änderung gibt es keine neue Version.
    let (status, _) = portal
        .call(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Felder ändern, Passwort nicht mitschicken: es bleibt erhalten.
    let mut changed = mail("");
    changed["fields"]["in_host"] = json!("neu.example.org");
    changed.as_object_mut().unwrap().remove("secrets");
    let detail = portal
        .ok(
            Method::PUT,
            &format!("{path}/payloads/{payload_id}"),
            Some(changed),
        )
        .await;
    assert_eq!(detail["draft_dirty"], true);
    assert_eq!(detail["payloads"][0]["secrets"], json!(["in_password"]));
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;

    let v1 = portal.download(id, 1).await;
    let v2 = portal.download(id, 2).await;
    assert_eq!(
        first_payload(&v1)["IncomingMailServerHostName"].as_string(),
        Some("imap.example.org")
    );
    assert_eq!(
        first_payload(&v2)["IncomingMailServerHostName"].as_string(),
        Some("neu.example.org")
    );
    assert_eq!(
        first_payload(&v2)["IncomingPassword"].as_string(),
        Some(PASSWORD)
    );
    // Gleiche Bezeichner und UUIDs: Version 2 ersetzt Version 1 am Gerät.
    for key in ["PayloadIdentifier", "PayloadUUID"] {
        assert_eq!(v1[key], v2[key]);
        assert_eq!(first_payload(&v1)[key], first_payload(&v2)[key]);
    }
    assert!(
        v1["PayloadIdentifier"]
            .as_string()
            .unwrap()
            .starts_with("org.example.mopo.")
    );
    assert!(
        v1["PayloadDescription"]
            .as_string()
            .unwrap()
            .starts_with("Version 1 vom ")
    );
    assert!(
        v2["PayloadDescription"]
            .as_string()
            .unwrap()
            .starts_with("Version 2 vom ")
    );

    // Die Vorschau einer alten Version zeigt deren Stand, geschwärzt.
    let old = portal
        .ok(Method::GET, &format!("{path}/versions/1/preview"), None)
        .await;
    let xml = old["xml"].as_str().unwrap();
    assert!(xml.contains("imap.example.org") && !xml.contains(PASSWORD));

    // Passwort löschen: die nächste Version enthält keines mehr, Version 2 weiterhin.
    let mut cleared = mail("");
    cleared["secrets"] = json!({ "in_password": null });
    portal
        .ok(
            Method::PUT,
            &format!("{path}/payloads/{payload_id}"),
            Some(cleared),
        )
        .await;
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    assert!(!first_payload(&portal.download(id, 3).await).contains_key("IncomingPassword"));
    assert_eq!(
        first_payload(&portal.download(id, 2).await)["IncomingPassword"].as_string(),
        Some(PASSWORD)
    );

    let (status, _) = portal
        .raw(
            Method::GET,
            &format!("{path}/versions/9/download"),
            Some(&portal.admin),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn fehler_je_feld() {
    let portal = setup().await;
    let (status, body) = portal
        .call(Method::POST, "/api/profiles", Some(json!({ "name": "  " })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"][0]["field"], "name");

    let id = portal.new_profile("WLAN").await;
    let path = format!("/api/profiles/{id}/payloads");
    let (status, body) = portal
        .call(
            Method::POST,
            &path,
            Some(json!({ "kind": "wifi", "fields": {}, "secrets": { "password": "kurz" } })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let fields: Vec<&str> = body["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, ["ssid", "password"]);

    let (status, _) = portal
        .call(Method::POST, &path, Some(json!({ "kind": "fax" })))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Nichts davon wurde gespeichert.
    assert_eq!(
        portal
            .ok(Method::GET, &format!("/api/profiles/{id}"), None)
            .await["payload_count"],
        0
    );
}

#[tokio::test]
async fn wlan_ohne_verschluesselung_verliert_das_passwort() {
    let portal = setup().await;
    let id = portal.new_profile("WLAN").await;
    let path = format!("/api/profiles/{id}");
    let wifi = json!({ "kind": "wifi", "fields": { "ssid": "Zuhause" }, "secrets": { "password": "langes-passwort" } });
    let detail = portal
        .ok(Method::POST, &format!("{path}/payloads"), Some(wifi))
        .await;
    let payload_id = detail["payloads"][0]["id"].as_i64().unwrap();
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let v1 = portal.download(id, 1).await;
    assert_eq!(
        first_payload(&v1)["Password"].as_string(),
        Some("langes-passwort")
    );
    assert_eq!(
        first_payload(&v1)["EncryptionType"].as_string(),
        Some("Any")
    );

    let open = json!({ "fields": { "ssid": "Zuhause", "encryption": "None" } });
    let detail = portal
        .ok(
            Method::PUT,
            &format!("{path}/payloads/{payload_id}"),
            Some(open),
        )
        .await;
    assert_eq!(detail["payloads"][0]["secrets"], json!([]));
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    assert!(!first_payload(&portal.download(id, 2).await).contains_key("Password"));
}

#[tokio::test]
async fn loeschen_duplizieren_archivieren() {
    let portal = setup().await;
    let id = portal.new_profile("Original").await;
    let path = format!("/api/profiles/{id}");
    let detail = portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(mail(PASSWORD)),
        )
        .await;
    let payload_id = detail["payloads"][0]["id"].as_i64().unwrap();

    // Die Kopie hat eigene Bezeichner, aber dieselben Inhalte samt Passwort.
    let copy = portal
        .ok(Method::POST, &format!("{path}/duplicate"), None)
        .await;
    let copy_id = copy["id"].as_i64().unwrap();
    assert_eq!(copy["name"], "Kopie von Original");
    assert_ne!(copy["identifier"], detail["identifier"]);
    portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{copy_id}/publish"),
            Some(json!({})),
        )
        .await;
    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let (a, b) = (
        portal.download(id, 1).await,
        portal.download(copy_id, 1).await,
    );
    assert_eq!(
        first_payload(&b)["IncomingPassword"].as_string(),
        Some(PASSWORD)
    );
    assert_ne!(a["PayloadUUID"], b["PayloadUUID"]);
    assert_ne!(
        first_payload(&a)["PayloadUUID"],
        first_payload(&b)["PayloadUUID"]
    );

    // Ein fremder Payload lässt sich nicht über ein anderes Profil ändern oder löschen.
    let foreign = format!("/api/profiles/{copy_id}/payloads/{payload_id}");
    assert_eq!(
        portal.call(Method::DELETE, &foreign, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        portal.call(Method::PUT, &foreign, Some(mail("x"))).await.0,
        StatusCode::NOT_FOUND
    );

    // Veröffentlichte Profile werden archiviert, nicht gelöscht.
    assert_eq!(
        portal.call(Method::DELETE, &path, None).await.0,
        StatusCode::CONFLICT
    );
    let archived = portal
        .ok(
            Method::POST,
            &format!("{path}/archive"),
            Some(json!({ "archived": true })),
        )
        .await;
    assert_eq!(archived["archived"], true);

    let fresh = portal.new_profile("Versuch").await;
    assert_eq!(
        portal
            .call(Method::DELETE, &format!("/api/profiles/{fresh}"), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        portal
            .call(Method::GET, &format!("/api/profiles/{fresh}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // Payload löschen entfernt auch sein Geheimnis.
    portal
        .ok(
            Method::DELETE,
            &format!("{path}/payloads/{payload_id}"),
            None,
        )
        .await;
    let (left,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM payload_secrets WHERE payload_id = ?")
            .bind(payload_id)
            .fetch_one(&portal.pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
}

/// Ein Profil mit allen sieben Arten, verglichen mit dem gespeicherten Sollstand.
/// Nach einer gewollten Änderung: `MOPO_UPDATE_GOLDEN=1 cargo test sollstand` und die Datei durchsehen.
#[test]
fn sollstand_aller_arten() {
    let fields = |v: Value| v.as_object().unwrap().clone();
    let payload = |n: u8, kind: &str, f: Value, secrets: &[&str]| PayloadData {
        kind: kind.into(),
        uuid: format!("00000000-0000-4000-8000-0000000000{n:02}"),
        fields: fields(f),
        secrets: secrets.iter().map(|s| s.to_string()).collect(),
        marks: HashMap::new(),
    };
    let der = STANDARD.encode([0x30u8, 0x03, 0x02, 0x01, 0x01]);
    let png = STANDARD.encode(b"\x89PNG\r\n\x1a\n");
    let snapshot = Snapshot {
        name: "Familie Beispiel".into(),
        description: "Konten für das iPhone".into(),
        organization: "Beispiel".into(),
        identifier: "org.example.mopo.test".into(),
        uuid: "00000000-0000-4000-8000-000000000000".into(),
        removal_date: None,
        consent_text: String::new(),
        payloads: vec![
            payload(
                1,
                "mail",
                json!({
                    "description": "Privat", "name": "Erika Beispiel", "email": "erika@example.org",
                    "account_type": "EmailTypeIMAP",
                    "in_host": "imap.example.org", "in_port": 993, "in_ssl": true, "in_auth": "EmailAuthPassword",
                    "in_username": "erika",
                    "out_host": "smtp.example.org", "out_port": 587, "out_ssl": true, "out_auth": "EmailAuthPassword",
                    "out_username": "erika", "out_same_password": false
                }),
                &["in_password", "out_password"],
            ),
            payload(
                2,
                "caldav",
                json!({
                    "description": "Kalender", "host": "dav.example.org", "port": 443, "ssl": true,
                    "principal_url": "https://dav.example.org/principals/erika/", "username": "erika"
                }),
                &["password"],
            ),
            payload(
                3,
                "carddav",
                json!({ "description": "Kontakte", "host": "dav.example.org", "ssl": true, "username": "erika" }),
                &[],
            ),
            payload(
                4,
                "subscribed_calendar",
                json!({ "description": "Müllabfuhr", "url": "https://example.org/muell.ics" }),
                &[],
            ),
            payload(
                5,
                "wifi",
                json!({
                    "ssid": "Zuhause", "encryption": "WPA2", "auto_join": true, "hidden": false,
                    "disable_mac_randomization": false
                }),
                &["password"],
            ),
            payload(
                6,
                "certificate",
                json!({ "role": "com.apple.security.root", "content": { "name": "ca.cer", "data": der } }),
                &[],
            ),
            payload(
                7,
                "identity",
                json!({ "content": { "name": "erika.p12" } }),
                &["content", "password"],
            ),
            payload(
                8,
                "web_clip",
                json!({
                    "label": "Portal", "url": "https://example.org/", "icon": { "name": "icon.png", "data": png },
                    "removable": true, "fullscreen": false
                }),
                &[],
            ),
        ],
    };
    let secret = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<HashMap<_, _>>()
    };
    let secrets = HashMap::from([
        (
            snapshot.payloads[0].uuid.clone(),
            secret(&[("in_password", "eingang"), ("out_password", "ausgang")]),
        ),
        (
            snapshot.payloads[1].uuid.clone(),
            secret(&[("password", "kalender")]),
        ),
        (
            snapshot.payloads[4].uuid.clone(),
            secret(&[("password", "wlan-passwort")]),
        ),
        (
            snapshot.payloads[6].uuid.clone(),
            secret(&[("content", "MAA="), ("password", "p12")]),
        ),
    ]);
    let stamp = Stamp {
        number: 3,
        published_at: 1_798_502_400,
    };
    let actual =
        String::from_utf8(render(&snapshot, Secrets::Real(&secrets), Some(stamp)).unwrap())
            .unwrap();

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/alle-arten.mobileconfig"
    );
    if std::env::var_os("MOPO_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
        std::fs::write(path, &actual).unwrap();
    }
    let expected =
        std::fs::read_to_string(path).expect("Sollstand fehlt; mit MOPO_UPDATE_GOLDEN=1 erzeugen");
    assert_eq!(actual, expected);

    // Die geschwärzte Fassung enthält kein einziges Geheimnis.
    let redacted =
        String::from_utf8(render(&snapshot, Secrets::Redacted, Some(stamp)).unwrap()).unwrap();
    for value in [
        "eingang",
        "ausgang",
        "kalender",
        "wlan-passwort",
        "MAA=",
        ">p12<",
    ] {
        assert!(!redacted.contains(value), "{value} in der Vorschau");
    }
    assert_eq!(redacted.matches("••••••••").count(), 5);
}

/// Die Arten aus Phase 3, verglichen mit dem gespeicherten Sollstand
/// (`tests/golden/neue-arten.mobileconfig`, erneuern mit `MOPO_UPDATE_GOLDEN=1 cargo test sollstand`).
#[test]
fn sollstand_neuer_arten() {
    let fields = |v: Value| v.as_object().unwrap().clone();
    let uuid = |n: u8| format!("00000000-0000-4000-8000-0000000001{n:02}");
    let payload = |n: u8, kind: &str, f: Value, secrets: &[&str]| PayloadData {
        kind: kind.into(),
        uuid: uuid(n),
        fields: fields(f),
        secrets: secrets.iter().map(|s| s.to_string()).collect(),
        marks: HashMap::new(),
    };
    let der = STANDARD.encode([0x30u8, 0x03, 0x02, 0x01, 0x01]);
    let font = STANDARD.encode(b"OTTO\x00\x01");
    let restrictions: serde_json::Map<String, Value> = mopo::payloads::kind("restrictions")
        .unwrap()
        .fields
        .iter()
        .map(|f| (f.key.to_owned(), f.default.clone().unwrap()))
        .chain([
            ("allowCamera".to_owned(), json!(false)),
            ("ratingApps".to_owned(), json!("300")),
        ])
        .collect();
    let snapshot = Snapshot {
        name: "Büro Beispiel".into(),
        description: String::new(),
        organization: "Beispiel".into(),
        identifier: "org.example.mopo.neu".into(),
        uuid: "00000000-0000-4000-8000-000000000100".into(),
        removal_date: Some("2027-06-30".into()),
        consent_text: "Dieses Profil richtet die Konten des Büros ein.".into(),
        payloads: vec![
            payload(
                1,
                "certificate",
                json!({ "role": "com.apple.security.root", "content": { "name": "ca.cer", "data": der } }),
                &[],
            ),
            payload(
                2,
                "identity",
                json!({ "content": { "name": "erika.p12" } }),
                &["content"],
            ),
            payload(
                3,
                "exchange",
                json!({
                    "email": "erika@example.org", "host": "mail.example.org", "ssl": true, "username": "erika",
                    "oauth": false, "past_days": "14", "mail": true, "contacts": true, "calendars": true,
                    "reminders": false, "notes": false, "prevent_move": true, "mail_drop": false
                }),
                &["password"],
            ),
            payload(
                4,
                "ldap",
                json!({
                    "description": "Adressbuch", "host": "ldap.example.org", "ssl": true, "username": "erika",
                    "search_base": "ou=people,dc=example,dc=org", "search_scope": "LDAPSearchSettingScopeSubtree"
                }),
                &["password"],
            ),
            // Ohne Suchbasis entfällt der ganze Sucheintrag.
            payload(
                5,
                "ldap",
                json!({ "host": "ldap2.example.org", "ssl": true, "search_scope": "LDAPSearchSettingScopeSubtree" }),
                &[],
            ),
            payload(
                6,
                "google",
                json!({ "email": "erika@example.com", "description": "Google" }),
                &[],
            ),
            payload(
                7,
                "wifi_enterprise",
                json!({
                    "ssid": "Büro", "encryption": "WPA2", "auto_join": true, "hidden": false, "eap_type": "25",
                    "username": "erika", "outer_identity": "anonymous", "anchor": uuid(1),
                    "server_names": ["radius.example.org", "*.example.org"]
                }),
                &["password"],
            ),
            payload(
                8,
                "wifi_enterprise",
                json!({ "ssid": "Büro-TLS", "encryption": "Any", "auto_join": true, "hidden": false, "eap_type": "13", "identity": uuid(2) }),
                &[],
            ),
            payload(
                9,
                "vpn_ikev2",
                json!({
                    "name": "Büro", "server": "vpn.example.org", "remote_id": "vpn.example.org", "local_id": "erika",
                    "auth": "None", "username": "erika", "on_demand": true, "all_traffic": false, "pfs": true
                }),
                &["password"],
            ),
            payload(
                10,
                "vpn_ikev2",
                json!({
                    "name": "Büro (Zertifikat)", "server": "vpn.example.org", "remote_id": "vpn.example.org",
                    "local_id": "erika", "auth": "Certificate", "identity": uuid(2), "on_demand": false,
                    "all_traffic": true, "pfs": false
                }),
                &[],
            ),
            payload(
                11,
                "vpn_ipsec",
                json!({ "name": "Alt", "server": "ipsec.example.org", "auth": "SharedSecret", "group": "buero", "username": "erika" }),
                &["shared_secret", "password"],
            ),
            payload(
                12,
                "vpn_l2tp",
                json!({ "name": "L2TP", "server": "l2tp.example.org", "username": "erika", "all_traffic": true }),
                &["password", "shared_secret"],
            ),
            payload(
                13,
                "wireguard",
                json!({ "name": "Zuhause", "server": "wg.example.org:51820", "on_demand": true }),
                &["config"],
            ),
            payload(
                14,
                "dns",
                json!({
                    "protocol": "HTTPS", "server_url": "https://dns.example.org/dns-query",
                    "addresses": ["192.0.2.53", "2001:db8::53"]
                }),
                &[],
            ),
            payload(
                15,
                "dns",
                json!({ "protocol": "TLS", "server_name": "dns.example.org", "match_domains": ["example.org"] }),
                &[],
            ),
            payload(
                16,
                "apn",
                json!({ "name": "internet.example", "auth": "CHAP", "username": "erika", "proxy": "proxy.example.org", "proxy_port": 8080 }),
                &["password"],
            ),
            payload(
                17,
                "passcode",
                json!({ "force": true, "simple": false, "alphanumeric": false, "min_length": 6, "max_inactivity": 5, "max_failed": 10 }),
                &[],
            ),
            payload(18, "restrictions", Value::Object(restrictions), &[]),
            payload(
                19,
                "font",
                json!({ "font": { "name": "Beispiel.otf", "data": font } }),
                &[],
            ),
            payload(
                20,
                "airprint",
                json!({ "host": "192.0.2.20", "path": "/ipp/print", "port": 631, "tls": true }),
                &[],
            ),
        ],
    };
    // Jeder Beispielinhalt muss auch die Prüfung beim Speichern bestehen.
    let all: Vec<(String, String)> = snapshot
        .payloads
        .iter()
        .map(|p| (p.uuid.clone(), p.kind.clone()))
        .collect();
    for p in &snapshot.payloads {
        let kind = mopo::payloads::kind(&p.kind).unwrap();
        let stored = p.secrets.iter().cloned().collect();
        let checked =
            mopo::payloads::check(kind, &p.fields, &serde_json::Map::new(), &stored, &all)
                .unwrap_or_else(|e| panic!("{}: {e:?}", p.kind));
        assert_eq!(
            checked.fields, p.fields,
            "{}: Prüfung ändert die Felder",
            p.kind
        );
    }

    let wg = "[Interface]\nPrivateKey = BEISPIEL\n\n[Peer]\nEndpoint = wg.example.org:51820\n";
    let secret = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<HashMap<_, _>>()
    };
    let secrets = HashMap::from([
        (uuid(2), secret(&[("content", "MAA=")])),
        (uuid(3), secret(&[("password", "exchange-pw")])),
        (uuid(4), secret(&[("password", "ldap-pw")])),
        (uuid(7), secret(&[("password", "wlan-pw")])),
        (uuid(9), secret(&[("password", "ikev2-pw")])),
        (
            uuid(11),
            secret(&[("shared_secret", "gruppe-geheim"), ("password", "xauth-pw")]),
        ),
        (
            uuid(12),
            secret(&[("password", "l2tp-pw"), ("shared_secret", "l2tp-geheim")]),
        ),
        (uuid(13), secret(&[("config", wg)])),
        (uuid(16), secret(&[("password", "apn-pw")])),
    ]);
    let stamp = Stamp {
        number: 1,
        published_at: 1_798_502_400,
    };
    let actual =
        String::from_utf8(render(&snapshot, Secrets::Real(&secrets), Some(stamp)).unwrap())
            .unwrap();

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/neue-arten.mobileconfig"
    );
    if std::env::var_os("MOPO_UPDATE_GOLDEN").is_some() {
        std::fs::write(path, &actual).unwrap();
    }
    let expected =
        std::fs::read_to_string(path).expect("Sollstand fehlt; mit MOPO_UPDATE_GOLDEN=1 erzeugen");
    assert_eq!(actual, expected);

    let redacted =
        String::from_utf8(render(&snapshot, Secrets::Redacted, Some(stamp)).unwrap()).unwrap();
    for value in ["-pw", "geheim", "BEISPIEL", "MAA="] {
        assert!(!redacted.contains(value), "{value} in der Vorschau");
    }
}

#[tokio::test]
async fn verweise_und_angaben_am_profil() {
    let portal = setup().await;
    let id = portal.new_profile("Büro").await;
    let path = format!("/api/profiles/{id}");
    let der = STANDARD.encode([0x30u8, 0x03, 0x02, 0x01, 0x01]);

    let with_cert = portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(json!({ "kind": "certificate", "fields": { "content": { "name": "ca.cer", "data": der } } })),
        )
        .await;
    let cert_uuid = with_cert["payloads"][0]["uuid"]
        .as_str()
        .unwrap()
        .to_owned();
    let cert_id = with_cert["payloads"][0]["id"].as_i64().unwrap();

    // Ein Verweis muss auf einen Inhalt der passenden Art in diesem Profil zeigen.
    let wifi = |anchor: &str| json!({ "kind": "wifi_enterprise", "fields": { "ssid": "Büro", "username": "erika", "anchor": anchor } });
    for bad in ["00000000-0000-4000-8000-000000000999", "x"] {
        let (status, body) = portal
            .call(Method::POST, &format!("{path}/payloads"), Some(wifi(bad)))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["fields"][0]["field"], "anchor");
    }
    portal
        .ok(
            Method::POST,
            &format!("{path}/payloads"),
            Some(wifi(&cert_uuid)),
        )
        .await;

    // Datum zum Entfernen und Hinweistext landen im Profil.
    let meta = |date: &str| json!({ "name": "Büro", "removal_date": date, "consent_text": "Bitte lesen." });
    let (status, body) = portal
        .call(Method::PUT, &path, Some(meta("2020-01-01")))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"][0]["field"], "removal_date");
    let saved = portal
        .ok(Method::PUT, &path, Some(meta("2199-12-31")))
        .await;
    assert_eq!(saved["removal_date"], "2199-12-31");

    portal
        .ok(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    let profile = portal.download(id, 1).await;
    assert!(profile["RemovalDate"].as_date().is_some());
    assert_eq!(
        profile["ConsentText"].as_dictionary().unwrap()["default"].as_string(),
        Some("Bitte lesen.")
    );
    let content = profile["PayloadContent"].as_array().unwrap();
    let eap = content[1].as_dictionary().unwrap()["EAPClientConfiguration"]
        .as_dictionary()
        .unwrap();
    assert_eq!(
        eap["PayloadCertificateAnchorUUID"].as_array().unwrap()[0].as_string(),
        Some(cert_uuid.as_str())
    );
    assert_eq!(
        eap["AcceptEAPTypes"].as_array().unwrap()[0].as_signed_integer(),
        Some(25)
    );

    // Die Kopie verweist auf ihr eigenes Zertifikat, nicht auf das des Originals.
    let copy = portal
        .ok(Method::POST, &format!("{path}/duplicate"), None)
        .await;
    let new_cert = copy["payloads"][0]["uuid"].as_str().unwrap();
    assert_ne!(new_cert, cert_uuid);
    assert_eq!(copy["payloads"][1]["fields"]["anchor"], new_cert);
    assert_eq!(copy["removal_date"], "2199-12-31");

    // Fehlt das Zertifikat, lässt sich nicht veröffentlichen, bis der Verweis bereinigt ist.
    portal
        .ok(Method::DELETE, &format!("{path}/payloads/{cert_id}"), None)
        .await;
    let (status, body) = portal
        .call(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("WLAN mit Anmeldung"),
        "{body}"
    );
}
