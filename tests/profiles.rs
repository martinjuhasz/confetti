//! Profiles through the real router chain: access, secrets, versions, rendering.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use common::*;
use confetti::render::{PayloadData, Secrets, Snapshot, Stamp, render};
use serde_json::{Value, json};

#[tokio::test]
async fn only_with_login() {
    let portal = setup().await;
    let id = portal.new_profile("Secret").await;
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
            .raw(method.clone(), &path, None, Some(json!({ "name": "x" })))
            .await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "without session {method} {path}"
        );
    }
}

#[tokio::test]
async fn password_leaves_the_service_only_in_the_finished_profile() {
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
    assert_eq!(created["payloads"][0]["title"], "Mail account: Private");

    // No API response contains the password, not even the preview.
    for p in [
        "/api/profiles".to_owned(),
        path.clone(),
        format!("{path}/preview"),
    ] {
        let (_, bytes) = portal.raw(Method::GET, &p, Some(&portal.admin), None).await;
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains(PASSWORD), "{p} contains the password");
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

    // Nowhere in the database is it stored in plain text.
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

    // The delivered profile contains it.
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
        Some(false)
    );
    // iOS does not take the incoming password for outgoing mail by itself.
    assert_eq!(payload["OutgoingPassword"].as_string(), Some(PASSWORD));
}

#[tokio::test]
async fn versions_are_immutable_and_replace_each_other() {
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
            Some(json!({ "note": "first" })),
        )
        .await;
    assert_eq!(published["latest_version"], 1);
    assert_eq!(published["draft_dirty"], false);
    assert_eq!(published["versions"][0]["note"], "first");
    assert_eq!(published["versions"][0]["published_by"], "admin");

    // Without a change there is no new version.
    let (status, _) = portal
        .call(Method::POST, &format!("{path}/publish"), Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Change fields without sending the password: it is kept.
    let mut changed = mail("");
    changed["fields"]["in_host"] = json!("new.example.org");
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
        Some("new.example.org")
    );
    assert_eq!(
        first_payload(&v2)["IncomingPassword"].as_string(),
        Some(PASSWORD)
    );
    // Same identifiers and UUIDs: version 2 replaces version 1 on the device.
    for key in ["PayloadIdentifier", "PayloadUUID"] {
        assert_eq!(v1[key], v2[key]);
        assert_eq!(first_payload(&v1)[key], first_payload(&v2)[key]);
    }
    assert!(
        v1["PayloadIdentifier"]
            .as_string()
            .unwrap()
            .starts_with("org.example.confetti.")
    );
    assert!(
        v1["PayloadDescription"]
            .as_string()
            .unwrap()
            .starts_with("Version 1 of ")
    );
    assert!(
        v2["PayloadDescription"]
            .as_string()
            .unwrap()
            .starts_with("Version 2 of ")
    );

    // The preview of an old version shows its state, redacted.
    let old = portal
        .ok(Method::GET, &format!("{path}/versions/1/preview"), None)
        .await;
    let xml = old["xml"].as_str().unwrap();
    assert!(xml.contains("imap.example.org") && !xml.contains(PASSWORD));

    // Clear the password: the next version no longer has one, version 2 still does.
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
    // Without a password the device asks, once for both servers.
    let third = portal.download(id, 3).await;
    let without = first_payload(&third);
    assert!(!without.contains_key("IncomingPassword") && !without.contains_key("OutgoingPassword"));
    assert_eq!(
        without["OutgoingPasswordSameAsIncomingPassword"].as_boolean(),
        Some(true)
    );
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
async fn errors_per_field() {
    let portal = setup().await;
    let (status, body) = portal
        .call(Method::POST, "/api/profiles", Some(json!({ "name": "  " })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["fields"][0]["field"], "name");

    let id = portal.new_profile("Wi-Fi").await;
    let path = format!("/api/profiles/{id}/payloads");
    let (status, body) = portal
        .call(
            Method::POST,
            &path,
            Some(json!({ "kind": "wifi", "fields": {}, "secrets": { "password": "short" } })),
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
    // None of it was stored.
    assert_eq!(
        portal
            .ok(Method::GET, &format!("/api/profiles/{id}"), None)
            .await["payload_count"],
        0
    );
}

#[tokio::test]
async fn wifi_without_encryption_loses_the_password() {
    let portal = setup().await;
    let id = portal.new_profile("Wi-Fi").await;
    let path = format!("/api/profiles/{id}");
    let wifi = json!({ "kind": "wifi", "fields": { "ssid": "Home" }, "secrets": { "password": "long-password" } });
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
        Some("long-password")
    );
    assert_eq!(
        first_payload(&v1)["EncryptionType"].as_string(),
        Some("Any")
    );

    let open = json!({ "fields": { "ssid": "Home", "encryption": "None" } });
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
async fn delete_duplicate_archive() {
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

    // The copy has its own identifiers but the same payloads including the password.
    let copy = portal
        .ok(Method::POST, &format!("{path}/duplicate"), None)
        .await;
    let copy_id = copy["id"].as_i64().unwrap();
    assert_eq!(copy["name"], "Copy of Original");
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

    // A payload of another profile cannot be changed or deleted through this profile.
    let foreign = format!("/api/profiles/{copy_id}/payloads/{payload_id}");
    assert_eq!(
        portal.call(Method::DELETE, &foreign, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        portal.call(Method::PUT, &foreign, Some(mail("x"))).await.0,
        StatusCode::NOT_FOUND
    );

    // Published profiles are archived, not deleted.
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

    let fresh = portal.new_profile("Trial").await;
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

    // Deleting a payload also removes its secret.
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

/// A profile with all the basic kinds, compared with the stored golden file.
/// After an intended change: `CONFETTI_UPDATE_GOLDEN=1 cargo test golden` and review the file.
#[test]
fn golden_all_kinds() {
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
        name: "Example Family".into(),
        description: "Accounts for the iPhone".into(),
        organization: "Example".into(),
        identifier: "org.example.confetti.test".into(),
        uuid: "00000000-0000-4000-8000-000000000000".into(),
        removal_date: None,
        consent_text: String::new(),
        payloads: vec![
            payload(
                1,
                "mail",
                json!({
                    "description": "Private", "name": "Robin Example", "email": "robin@example.org",
                    "account_type": "EmailTypeIMAP",
                    "in_host": "imap.example.org", "in_port": 993, "in_ssl": true, "in_auth": "EmailAuthPassword",
                    "in_username": "robin",
                    "out_host": "smtp.example.org", "out_port": 587, "out_ssl": true, "out_auth": "EmailAuthPassword",
                    "out_username": "robin", "out_same_password": false
                }),
                &["in_password", "out_password"],
            ),
            payload(
                2,
                "caldav",
                json!({
                    "description": "Calendar", "host": "dav.example.org", "port": 443, "ssl": true,
                    "principal_url": "https://dav.example.org/principals/robin/", "username": "robin"
                }),
                &["password"],
            ),
            payload(
                3,
                "carddav",
                json!({ "description": "Contacts", "host": "dav.example.org", "ssl": true, "username": "robin" }),
                &[],
            ),
            payload(
                4,
                "subscribed_calendar",
                // Deliberately a non-ASCII description: the profile must carry it unchanged.
                json!({ "description": "Jörg's calendar", "url": "https://example.org/calendar.ics" }),
                &[],
            ),
            payload(
                5,
                "wifi",
                json!({
                    "ssid": "Home", "encryption": "WPA2", "auto_join": true, "hidden": false,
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
                json!({ "content": { "name": "robin.p12" } }),
                &["content", "password"],
            ),
            payload(
                8,
                "web_clip",
                json!({
                    "label": "Portal", "url": "https://example.org/", "icon": { "name": "icon.png", "data": png },
                    "removable": true, "fullscreen": true, "stay_fullscreen": true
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
            secret(&[
                ("in_password", "incoming-secret"),
                ("out_password", "outgoing-secret"),
            ]),
        ),
        (
            snapshot.payloads[1].uuid.clone(),
            secret(&[("password", "caldav-secret")]),
        ),
        (
            snapshot.payloads[4].uuid.clone(),
            secret(&[("password", "wifi-password")]),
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
        "/tests/golden/all-kinds.mobileconfig"
    );
    if std::env::var_os("CONFETTI_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
        std::fs::write(path, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(path)
        .expect("golden file missing; create it with CONFETTI_UPDATE_GOLDEN=1");
    assert_eq!(actual, expected);

    // The redacted version contains not a single secret.
    let redacted =
        String::from_utf8(render(&snapshot, Secrets::Redacted, Some(stamp)).unwrap()).unwrap();
    for value in [
        "incoming-secret",
        "outgoing-secret",
        "caldav-secret",
        "wifi-password",
        "MAA=",
        ">p12<",
    ] {
        assert!(!redacted.contains(value), "{value} in the preview");
    }
    assert_eq!(redacted.matches("••••••••").count(), 5);
}

/// The further kinds, compared with the stored golden file
/// (`tests/golden/more-kinds.mobileconfig`, regenerate with `CONFETTI_UPDATE_GOLDEN=1 cargo test golden`).
#[test]
fn golden_more_kinds() {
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
    let restrictions: serde_json::Map<String, Value> = confetti::payloads::kind("restrictions")
        .unwrap()
        .fields
        .iter()
        .map(|f| (f.key.to_owned(), f.default.clone().unwrap()))
        .chain([("allowScreenShot".to_owned(), json!(false))])
        .collect();
    let snapshot = Snapshot {
        name: "Example Office".into(),
        description: String::new(),
        organization: "Example".into(),
        identifier: "org.example.confetti.more".into(),
        uuid: "00000000-0000-4000-8000-000000000100".into(),
        removal_date: Some("2027-06-30".into()),
        consent_text: "This profile sets up the accounts of the office.".into(),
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
                json!({ "content": { "name": "robin.p12" } }),
                &["content"],
            ),
            payload(
                3,
                "exchange",
                json!({
                    "email": "robin@example.org", "host": "mail.example.org", "ssl": true, "username": "robin",
                    "oauth": false, "past_days": "14", "mail": true, "contacts": true, "calendars": true,
                    "reminders": false, "notes": false, "prevent_move": true, "mail_drop": false
                }),
                &["password"],
            ),
            payload(
                4,
                "ldap",
                json!({
                    "description": "Directory", "host": "ldap.example.org", "ssl": true, "username": "robin",
                    "search_base": "ou=people,dc=example,dc=org", "search_scope": "LDAPSearchSettingScopeSubtree"
                }),
                &["password"],
            ),
            // Without a search base the whole search entry is omitted.
            payload(
                5,
                "ldap",
                json!({ "host": "ldap2.example.org", "ssl": true, "search_scope": "LDAPSearchSettingScopeSubtree" }),
                &[],
            ),
            payload(
                6,
                "google",
                json!({ "email": "robin@example.com", "description": "Google" }),
                &[],
            ),
            payload(
                7,
                "wifi_enterprise",
                json!({
                    // Deliberately an umlaut in the network name.
                    "ssid": "Büro", "encryption": "WPA2", "auto_join": true, "hidden": false, "eap_type": "25",
                    "username": "robin", "outer_identity": "anonymous", "anchor": uuid(1),
                    "server_names": ["radius.example.org", "*.example.org"]
                }),
                &["password"],
            ),
            payload(
                8,
                "wifi_enterprise",
                json!({ "ssid": "Office-TLS", "encryption": "Any", "auto_join": true, "hidden": false, "eap_type": "13", "identity": uuid(2) }),
                &[],
            ),
            payload(
                9,
                "vpn_ikev2",
                json!({
                    "name": "Office", "server": "vpn.example.org", "remote_id": "vpn.example.org", "local_id": "robin",
                    "auth": "None", "username": "robin", "on_demand": true, "on_demand_network": "Cellular", "on_demand_domains": ["office.example.org"],
                    "on_demand_probe": "https://office.example.org/", "all_traffic": false, "pfs": true
                }),
                &["password"],
            ),
            payload(
                10,
                "vpn_ikev2",
                json!({
                    "name": "Office (certificate)", "server": "vpn.example.org", "remote_id": "vpn.example.org",
                    "local_id": "robin", "auth": "Certificate", "identity": uuid(2), "on_demand": false,
                    "all_traffic": true, "exclude_local": false,
                    "exclude_cellular_services": true, "exclude_apns": true, "exclude_devices": true, "pfs": false
                }),
                &[],
            ),
            payload(
                11,
                "vpn_ipsec",
                json!({ "name": "Legacy", "server": "ipsec.example.org", "auth": "SharedSecret", "group": "office", "username": "robin" }),
                &["shared_secret", "password"],
            ),
            payload(
                12,
                "vpn_l2tp",
                json!({ "name": "L2TP", "server": "l2tp.example.org", "username": "robin", "all_traffic": true }),
                &["password", "shared_secret"],
            ),
            payload(
                13,
                "wireguard",
                json!({ "name": "Home", "server": "wg.example.org:51820", "on_demand": true, "on_demand_exclude_ssids": ["Home Wi-Fi"] }),
                &["config"],
            ),
            payload(
                14,
                "dns",
                json!({
                    "name": "Example DNS", "protocol": "HTTPS", "server_url": "https://dns.example.org/dns-query",
                    "addresses": ["192.0.2.53", "2001:db8::53"], "exclude_ssids": ["Home Wi-Fi"], "failover": true
                }),
                &[],
            ),
            payload(
                15,
                "dns",
                json!({ "name": "Office DNS", "protocol": "TLS", "server_name": "dns.example.org", "match_domains": ["example.org"], "failover": false }),
                &[],
            ),
            payload(
                16,
                "apn",
                json!({ "name": "internet.example", "auth": "CHAP", "username": "robin", "proxy": "proxy.example.org", "proxy_port": 8080 }),
                &["password"],
            ),
            payload(
                17,
                "passcode",
                json!({ "complex": true, "alphanumeric": false, "min_length": 6, "max_inactivity": 5, "max_failed": 10 }),
                &[],
            ),
            payload(18, "restrictions", Value::Object(restrictions), &[]),
            payload(
                19,
                "font",
                json!({ "font": { "name": "Example.otf", "data": font } }),
                &[],
            ),
            payload(
                20,
                "airprint",
                json!({ "host": "192.0.2.20", "path": "/ipp/print", "port": 631, "tls": true }),
                &[],
            ),
            payload(
                21,
                "scep",
                json!({
                    "url": "https://scep.example.org/scep", "ca_name": "office", "subject": ["CN=robin", "O=Example, Inc."],
                    "san_email": "robin@example.org", "key_size": "2048", "key_usage": "5", "extractable": false
                }),
                &["challenge"],
            ),
            payload(
                22,
                "acme",
                json!({
                    "url": "https://acme.example.org/directory", "subject": ["CN=robin", "1.2.3.4=example"],
                    "san_dns": "robin.example.org", "extended_usage": ["1.3.6.1.5.5.7.3.2"], "key_size": "384",
                    "key_usage": "1", "hardware_bound": true, "attest": true
                }),
                &["client_identifier"],
            ),
            payload(
                23,
                "airplay",
                json!({ "device": "Living Room" }),
                &["password"],
            ),
            payload(
                24,
                "mail",
                json!({
                    "description": "Signed", "email": "robin@example.org", "account_type": "EmailTypeIMAP",
                    "in_host": "imap.example.org", "in_port": 993, "in_ssl": true, "in_auth": "EmailAuthPassword",
                    "in_path_prefix": "INBOX", "out_host": "smtp.example.org", "out_port": 587, "out_ssl": true,
                    "out_auth": "EmailAuthPassword", "out_same_password": false, "prevent_move": true,
                    "prevent_app_sheet": true, "exclude_recents": true, "mail_drop": true, "smime_sign": true,
                    "smime_sign_identity": uuid(2), "smime_encrypt_identity": uuid(21), "smime_encrypt": true,
                    "smime_encrypt_switch": true
                }),
                &[],
            ),
            payload(
                25,
                "wifi",
                json!({
                    "ssid": "Proxy", "encryption": "WPA3", "auto_join": true, "hidden": false,
                    "disable_mac_randomization": false, "proxy": "Manual", "proxy_server": "proxy.example.org",
                    "proxy_port": 3128, "proxy_username": "robin"
                }),
                &["password", "proxy_password"],
            ),
            payload(
                26,
                "wifi_enterprise",
                json!({
                    "ssid": "PAC", "encryption": "Any", "auto_join": true, "hidden": false, "eap_type": "13",
                    "identity": uuid(22), "proxy": "Auto", "proxy_pac_url": "https://proxy.example.org/proxy.pac",
                    "proxy_pac_fallback": true
                }),
                &[],
            ),
            payload(
                27,
                "vpn_ipsec",
                json!({
                    "name": "On demand", "server": "ipsec.example.org", "auth": "Certificate", "identity": uuid(2),
                    "on_demand": true, "on_demand_exclude_ssids": ["Home Wi-Fi"], "dns_servers": ["192.0.2.53"],
                    "dns_match_domains": ["example.org"], "dns_search_domains": ["example.org"]
                }),
                &[],
            ),
            payload(
                28,
                "vpn_domains",
                json!({
                    "name": "Intranet", "server": "vpn.example.org", "remote_id": "vpn.example.org", "local_id": "robin",
                    "auth": "Certificate", "identity": uuid(2), "pfs": true,
                    "safari_domains": ["intranet.example.org"], "excluded_domains": ["www.example.org"]
                }),
                &[],
            ),
            payload(
                29,
                "caldav",
                json!({ "description": "Internal", "host": "dav.example.org", "ssl": true, "username": "robin", "vpn": uuid(28) }),
                &[],
            ),
        ],
    };
    // Every sample payload must also pass the check applied when saving.
    let all: Vec<(String, String)> = snapshot
        .payloads
        .iter()
        .map(|p| (p.uuid.clone(), p.kind.clone()))
        .collect();
    for p in &snapshot.payloads {
        let kind = confetti::payloads::kind(&p.kind).unwrap();
        let stored = p.secrets.iter().cloned().collect();
        let checked =
            confetti::payloads::check(kind, &p.fields, &serde_json::Map::new(), &stored, &all)
                .unwrap_or_else(|e| panic!("{}: {e:?}", p.kind));
        for (key, value) in &p.fields {
            assert_eq!(
                checked.fields.get(key),
                Some(value),
                "{}: the check changes {key}",
                p.kind
            );
        }
    }

    let wg = "[Interface]\nPrivateKey = EXAMPLEKEY\n\n[Peer]\nEndpoint = wg.example.org:51820\n";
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
        (uuid(7), secret(&[("password", "wifi-pw")])),
        (uuid(9), secret(&[("password", "ikev2-pw")])),
        (
            uuid(11),
            secret(&[("shared_secret", "group-psk"), ("password", "xauth-pw")]),
        ),
        (
            uuid(12),
            secret(&[("password", "l2tp-pw"), ("shared_secret", "l2tp-psk")]),
        ),
        (uuid(13), secret(&[("config", wg)])),
        (uuid(16), secret(&[("password", "apn-pw")])),
        (uuid(21), secret(&[("challenge", "scep-pw")])),
        (uuid(22), secret(&[("client_identifier", "acme-pw")])),
        (uuid(23), secret(&[("password", "airplay-pw")])),
        (
            uuid(25),
            secret(&[("password", "wifi2-pw"), ("proxy_password", "proxy-pw")]),
        ),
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
        "/tests/golden/more-kinds.mobileconfig"
    );
    if std::env::var_os("CONFETTI_UPDATE_GOLDEN").is_some() {
        std::fs::write(path, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(path)
        .expect("golden file missing; create it with CONFETTI_UPDATE_GOLDEN=1");
    assert_eq!(actual, expected);

    let redacted =
        String::from_utf8(render(&snapshot, Secrets::Redacted, Some(stamp)).unwrap()).unwrap();
    for value in ["-pw", "-psk", "EXAMPLEKEY", "MAA="] {
        assert!(!redacted.contains(value), "{value} in the preview");
    }
}

#[tokio::test]
async fn references_and_profile_settings() {
    let portal = setup().await;
    let id = portal.new_profile("Office").await;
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

    // A reference must point to a payload of the matching kind in this profile.
    let wifi = |anchor: &str| json!({ "kind": "wifi_enterprise", "fields": { "ssid": "Office", "username": "robin", "anchor": anchor } });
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

    // Removal date and consent text end up in the profile.
    let meta = |date: &str| json!({ "name": "Office", "removal_date": date, "consent_text": "Please read." });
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
        Some("Please read.")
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

    // The copy refers to its own certificate, not to the original's.
    let copy = portal
        .ok(Method::POST, &format!("{path}/duplicate"), None)
        .await;
    let new_cert = copy["payloads"][0]["uuid"].as_str().unwrap();
    assert_ne!(new_cert, cert_uuid);
    assert_eq!(copy["payloads"][1]["fields"]["anchor"], new_cert);
    assert_eq!(copy["removal_date"], "2199-12-31");

    // If the certificate is missing, publishing fails until the reference is cleaned up.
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
            .contains("Wi-Fi with sign-in"),
        "{body}"
    );
}

/// iOS takes one AirPlay payload per device, so several destinations end up in the same one.
#[test]
fn airplay_passwords_share_a_payload() {
    let uuid = |n: u8| format!("00000000-0000-4000-8000-0000000002{n:02}");
    let names = ["Living Room", "Office"];
    let mut snapshot = Snapshot {
        name: "AirPlay".into(),
        description: String::new(),
        organization: String::new(),
        identifier: "org.example.confetti.airplay".into(),
        uuid: uuid(0),
        removal_date: None,
        consent_text: String::new(),
        payloads: Vec::new(),
    };
    let mut secrets = HashMap::new();
    for (n, name) in (1..).zip(names) {
        snapshot.payloads.push(PayloadData {
            kind: "airplay".into(),
            uuid: uuid(n),
            fields: json!({ "device": name }).as_object().unwrap().clone(),
            secrets: vec!["password".into()],
            marks: HashMap::new(),
        });
        let password = HashMap::from([("password".to_owned(), format!("{name}-pw"))]);
        secrets.insert(uuid(n), password);
    }
    let bytes = render(&snapshot, Secrets::Real(&secrets), None).unwrap();
    let profile = plist::from_bytes::<plist::Dictionary>(&bytes).unwrap();
    let content = profile["PayloadContent"].as_array().unwrap();
    assert_eq!(content.len(), 1);
    let entries = content[0].as_dictionary().unwrap()["Passwords"]
        .as_array()
        .unwrap();
    for (entry, name) in entries.iter().zip(names) {
        let entry = entry.as_dictionary().unwrap();
        assert_eq!(entry["DeviceName"].as_string(), Some(name));
        assert_eq!(
            entry["Password"].as_string(),
            Some(format!("{name}-pw").as_str())
        );
    }
    assert_eq!(entries.len(), 2);
    let redacted = String::from_utf8(render(&snapshot, Secrets::Redacted, None).unwrap()).unwrap();
    assert!(!redacted.contains("-pw"));
}
