//! Path A: download links, the install page and the audit log.

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;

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

    // The token is stored nowhere in the database, not even in the audit log.
    let stored: Vec<(String,)> = sqlx::query_as(
        "SELECT token_hash FROM download_links UNION ALL SELECT text FROM audit_log",
    )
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

#[tokio::test]
async fn audit_log_names_actions_but_no_secrets() {
    let portal = setup().await;
    let id = published(&portal, "Mail").await;
    let (link_id, page) = new_link(&portal, id, false).await;
    device(&portal, &format!("{page}/profile.mobileconfig")).await;
    portal.download(id, 1).await;
    portal
        .ok(
            Method::DELETE,
            &format!("/api/profiles/{id}/links/{link_id}"),
            None,
        )
        .await;
    let fresh = portal.new_profile("Trial").await;
    portal
        .ok(Method::DELETE, &format!("/api/profiles/{fresh}"), None)
        .await;

    let log = portal.ok(Method::GET, "/api/audit", None).await;
    let texts: Vec<(&str, &str)> = log
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .map(|e| (e["actor"].as_str().unwrap(), e["text"].as_str().unwrap()))
        .collect();
    let expected = [
        ("admin", "Profile created"),
        ("admin", "Payload added: Mail account: Private"),
        ("admin", "Version 1 published"),
        ("admin", "Link “Robin's iPhone” created, valid until "),
        (
            "Device (link)",
            "Version 1 downloaded via link “Robin's iPhone”",
        ),
        ("admin", "Version 1 downloaded as a file"),
        ("admin", "Link “Robin's iPhone” revoked"),
        ("admin", "Profile created"),
        ("admin", "Profile “Trial” deleted"),
    ];
    assert_eq!(texts.len(), expected.len(), "{texts:?}");
    for ((actor, text), (want_actor, want_text)) in texts.iter().zip(expected) {
        assert_eq!(*actor, want_actor);
        assert!(text.starts_with(want_text), "{text}");
    }
    assert!(!log.to_string().contains(PASSWORD));

    // Filtered by profile, the entries of the other profile are missing.
    let only = portal
        .ok(Method::GET, &format!("/api/audit?profile_id={id}"), None)
        .await;
    assert_eq!(only.as_array().unwrap().len(), 7);
}
