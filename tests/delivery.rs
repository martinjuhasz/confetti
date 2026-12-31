//! Download links, the install page and API tokens.

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{Value, json};

/// A published profile with a mail account including its password.
async fn published(portal: &Portal, name: &str) -> i64 {
    let id = portal.new_profile(name).await;
    portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{id}/payloads"),
            Some(mail(PASSWORD)),
        )
        .await;
    portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{id}/publish"),
            Some(json!({})),
        )
        .await;
    id
}

/// Creates a link and returns (ID, path of the install page).
async fn new_link(portal: &Portal, id: i64, single_use: bool) -> (i64, String) {
    let body = json!({ "label": "Robin's iPhone", "hours": 24, "single_use": single_use });
    let created = portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{id}/links"),
            Some(body),
        )
        .await;
    let url = created["url"].as_str().unwrap();
    assert!(created["qr_svg"].as_str().unwrap().starts_with("<?xml"));
    assert_eq!(created["link"]["status"], "active");
    (
        created["link"]["id"].as_i64().unwrap(),
        url.strip_prefix(ORIGIN).unwrap().to_owned(),
    )
}

/// Request without any sign-in, the way the device makes it.
async fn device(portal: &Portal, path: &str) -> (StatusCode, String) {
    let (status, bytes) = portal.raw(Method::GET, path, None, None).await;
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn link_serves_page_and_file_without_login() {
    let portal = setup().await;
    let draft = portal.new_profile("Draft").await;
    let body = json!({ "label": "x", "hours": 24 });
    let (status, _) = portal
        .call(
            Method::POST,
            &format!("/api/profiles/{draft}/links"),
            Some(body),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "no link without a version");

    let id = published(&portal, "Mail <b>Robin</b>").await;
    let links = format!("/api/profiles/{id}/links");
    let (status, bad) = portal
        .call(
            Method::POST,
            &links,
            Some(json!({ "label": " ", "hours": 5 })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad["fields"].as_array().unwrap().len(), 2);

    let (link_id, page) = new_link(&portal, id, false).await;
    let token = page.strip_prefix("/p/").unwrap();
    assert!(token.len() >= 43);

    // The install page names profile and version but no password, and escapes HTML in the name.
    let (status, html) = device(&portal, &page).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Mail &lt;b&gt;Robin&lt;/b&gt;") && !html.contains("<b>Robin"));
    assert!(html.contains("Version 1 of ") && html.contains("Safari"));
    assert!(html.contains(&format!("{page}/profile.mobileconfig")));
    assert!(!html.contains(PASSWORD));

    // The file contains the password; the download is counted.
    let (status, file) = device(&portal, &format!("{page}/profile.mobileconfig")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(file.contains("<key>IncomingPassword</key>") && file.contains(PASSWORD));
    let listed = portal.ok(Method::GET, &links, None).await;
    assert_eq!(
        (&listed[0]["use_count"], &listed[0]["last_version"]),
        (&json!(1), &json!(1))
    );

    // After the next publish the same link serves the new version.
    portal
        .ok(
            Method::PUT,
            &format!("/api/profiles/{id}"),
            Some(json!({ "name": "Mail" })),
        )
        .await;
    portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{id}/publish"),
            Some(json!({})),
        )
        .await;
    let (_, file) = device(&portal, &format!("{page}/profile.mobileconfig")).await;
    assert!(file.contains("Version 2 of "));

    // The token itself is stored nowhere in the database.
    let stored: Vec<(String,)> = sqlx::query_as("SELECT token_hash FROM download_links")
        .fetch_all(&portal.pool)
        .await
        .unwrap();
    assert!(stored.iter().all(|(text,)| !text.contains(token)));

    // Unknown, revoked, expired, archived: no file.
    assert_eq!(
        device(&portal, "/p/invented/profile.mobileconfig").await.0,
        StatusCode::NOT_FOUND
    );
    let (second_id, second) = new_link(&portal, id, false).await;
    assert_eq!(
        portal
            .call(Method::DELETE, &format!("{links}/{link_id}"), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    for path in [page.clone(), format!("{page}/profile.mobileconfig")] {
        let (status, body) = device(&portal, &path).await;
        assert_eq!(status, StatusCode::GONE);
        assert!(body.contains("revoked") && !body.contains(PASSWORD));
    }
    assert_eq!(
        device(&portal, &second).await.0,
        StatusCode::OK,
        "other links stay valid"
    );
    sqlx::query("UPDATE download_links SET expires_at = 1 WHERE id = ?")
        .bind(second_id)
        .execute(&portal.pool)
        .await
        .unwrap();
    assert_eq!(
        device(&portal, &format!("{second}/profile.mobileconfig"))
            .await
            .0,
        StatusCode::GONE
    );
    let listed = portal.ok(Method::GET, &links, None).await;
    assert_eq!(
        (&listed[0]["status"], &listed[1]["status"]),
        (&json!("expired"), &json!("revoked"))
    );

    let (_, third) = new_link(&portal, id, false).await;
    portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{id}/archive"),
            Some(json!({ "archived": true })),
        )
        .await;
    assert_eq!(
        device(&portal, &format!("{third}/profile.mobileconfig"))
            .await
            .0,
        StatusCode::GONE
    );
}

#[tokio::test]
async fn single_use_link_is_valid_for_exactly_one_download() {
    let portal = setup().await;
    let id = published(&portal, "Once").await;
    let (_, page) = new_link(&portal, id, true).await;
    // Viewing the page does not use it up.
    assert_eq!(device(&portal, &page).await.0, StatusCode::OK);
    assert_eq!(device(&portal, &page).await.0, StatusCode::OK);
    assert_eq!(
        device(&portal, &format!("{page}/profile.mobileconfig"))
            .await
            .0,
        StatusCode::OK
    );
    let (status, body) = device(&portal, &format!("{page}/profile.mobileconfig")).await;
    assert_eq!(status, StatusCode::GONE);
    assert!(!body.contains(PASSWORD));
    assert_eq!(device(&portal, &page).await.0, StatusCode::GONE);
    let listed = portal
        .ok(Method::GET, &format!("/api/profiles/{id}/links"), None)
        .await;
    assert_eq!(
        (&listed[0]["status"], &listed[0]["use_count"]),
        (&json!("used"), &json!(1))
    );
}

/// An API token does what a session does, from creating a profile to a link, but cannot manage tokens.
#[tokio::test]
async fn api_token_drives_the_whole_flow() {
    let portal = setup().await;
    let created = portal
        .ok(
            Method::POST,
            "/api/tokens",
            Some(json!({ "name": "Homelab agent" })),
        )
        .await;
    let token = created["token"].as_str().unwrap();
    assert!(token.starts_with("confetti_"));
    assert_eq!(created["tokens"][0]["name"], "Homelab agent");
    assert_eq!(created["tokens"][0]["last_used_at"], Value::Null);
    // Only the hash is stored, and listing never returns the token.
    let stored: Vec<(String,)> = sqlx::query_as("SELECT token_hash FROM api_tokens")
        .fetch_all(&portal.pool)
        .await
        .unwrap();
    assert!(stored.iter().all(|(hash,)| hash != token));
    let listed = portal.ok(Method::GET, "/api/tokens", None).await;
    assert!(!listed.to_string().contains(token));

    let bearer = format!("Bearer {token}");
    let call = async |method: Method, path: &str, body: Option<Value>| {
        let (status, bytes) = portal.raw(method, path, Some(&bearer), body).await;
        (
            status,
            serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
        )
    };

    let (status, me) = call(Method::GET, "/api/me", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["name"], "API token “Homelab agent”");

    let (status, profile) = call(
        Method::POST,
        "/api/profiles",
        Some(json!({ "name": "Home Wi-Fi" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = profile["id"].as_i64().unwrap();
    let (status, _) = call(
        Method::POST,
        &format!("/api/profiles/{id}/payloads"),
        Some(json!({ "kind": "wifi", "fields": { "ssid": "Example Net", "encryption": "None" } })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(
        Method::POST,
        &format!("/api/profiles/{id}/publish"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, link) = call(
        Method::POST,
        &format!("/api/profiles/{id}/links"),
        Some(json!({ "label": "Phone", "hours": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(link["url"].as_str().unwrap().starts_with(ORIGIN));

    let listed = portal.ok(Method::GET, "/api/tokens", None).await;
    assert!(listed[0]["last_used_at"].is_i64());

    // A token cannot list, create or revoke tokens.
    let token_id = listed[0]["id"].as_i64().unwrap();
    for (method, path, body) in [
        (Method::GET, "/api/tokens".to_owned(), None),
        (
            Method::POST,
            "/api/tokens".to_owned(),
            Some(json!({ "name": "Successor" })),
        ),
        (Method::DELETE, format!("/api/tokens/{token_id}"), None),
    ] {
        let (status, _) = call(method, &path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }

    // Wrong tokens are turned away, also when a valid session cookie could have been used instead.
    for wrong in ["Bearer confetti_wrong", "Bearer ", "Bearer something-else"] {
        let (status, _) = portal
            .raw(Method::GET, "/api/profiles", Some(wrong), None)
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{wrong}");
    }

    // After revoking, the token is worthless.
    portal
        .ok(Method::DELETE, &format!("/api/tokens/{token_id}"), None)
        .await;
    let (status, _) = call(Method::GET, "/api/profiles", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn token_needs_a_name() {
    let portal = setup().await;
    for name in ["", "   ", &"x".repeat(61)] {
        let (status, body) = portal
            .call(Method::POST, "/api/tokens", Some(json!({ "name": name })))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
        assert_eq!(body["fields"][0]["field"], "name");
    }
}

#[tokio::test]
async fn account_profiles_ask_to_remove_the_old_version_first() {
    const PAGE: &str = "Is an older version already installed?";
    const FILE: &str = "Remove it first, otherwise the device may ask for passwords.";
    const REPLACES: &str = "it replaces the old one";
    let dav = |kind: &str| json!({ "kind": kind, "fields": { "host": "dav.example.org", "username": "robin" }, "secrets": { "password": PASSWORD } });
    let wifi = json!({ "kind": "wifi", "fields": { "ssid": "Home" }, "secrets": { "password": PASSWORD } });
    let portal = setup().await;
    for (payloads, warned, network) in [
        (vec![mail(PASSWORD)], true, false),
        (vec![dav("caldav")], true, false),
        (vec![dav("carddav"), wifi.clone()], true, true),
        (vec![wifi], false, false),
    ] {
        let id = portal.new_profile("Home").await;
        for payload in payloads {
            let path = format!("/api/profiles/{id}/payloads");
            portal.ok(Method::POST, &path, Some(payload)).await;
        }
        let path = format!("/api/profiles/{id}/publish");
        portal.ok(Method::POST, &path, Some(json!({}))).await;
        let (_, page) = new_link(&portal, id, false).await;
        let (_, html) = device(&portal, &page).await;
        assert_eq!(html.contains(PAGE), warned);
        assert_eq!(html.contains(REPLACES), !warned);
        assert_eq!(html.contains("Its Wi-Fi and VPN are gone"), network);
        assert!(!html.contains(PASSWORD));
        let (_, file) = device(&portal, &format!("{page}/profile.mobileconfig")).await;
        assert_eq!(file.contains(FILE), warned);
    }
}
