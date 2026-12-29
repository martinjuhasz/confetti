//! Weg A: Download-Links, Anleitungsseite, Abruf durch Leser, Freigaben und Protokoll.

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use mopo::users::Role;
use serde_json::{Value, json};

/// Ein veröffentlichtes Profil mit einem Mail-Konto samt Passwort.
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

/// Legt einen Link an und liefert (ID, Pfad der Anleitungsseite).
async fn new_link(portal: &Portal, id: i64, single_use: bool) -> (i64, String) {
    let body = json!({ "label": "Erikas iPhone", "hours": 24, "single_use": single_use });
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

/// Abruf ohne jede Anmeldung, wie ihn das Gerät macht.
async fn device(portal: &Portal, path: &str) -> (StatusCode, String) {
    let (status, bytes) = portal.raw(Method::GET, path, None, None).await;
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn link_liefert_seite_und_datei_ohne_anmeldung() {
    let portal = setup().await;
    let draft = portal.new_profile("Entwurf").await;
    let body = json!({ "label": "x", "hours": 24 });
    let (status, _) = portal
        .call(
            Method::POST,
            &format!("/api/profiles/{draft}/links"),
            Some(body),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "ohne Version kein Link");

    let id = published(&portal, "Mail <b>Erika</b>").await;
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

    // Die Anleitungsseite nennt Profil und Version, aber kein Passwort, und entschärft HTML im Namen.
    let (status, html) = device(&portal, &page).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Mail &lt;b&gt;Erika&lt;/b&gt;") && !html.contains("<b>Erika"));
    assert!(html.contains("Version 1 vom ") && html.contains("Safari"));
    assert!(html.contains(&format!("{page}/profil.mobileconfig")));
    assert!(!html.contains(PASSWORD));

    // Die Datei enthält das Passwort; der Abruf wird gezählt.
    let (status, file) = device(&portal, &format!("{page}/profil.mobileconfig")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(file.contains("<key>IncomingPassword</key>") && file.contains(PASSWORD));
    let listed = portal.ok(Method::GET, &links, None).await;
    assert_eq!(
        (&listed[0]["use_count"], &listed[0]["last_version"]),
        (&json!(1), &json!(1))
    );

    // Derselbe Link liefert nach dem nächsten Veröffentlichen die neue Version.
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
    let (_, file) = device(&portal, &format!("{page}/profil.mobileconfig")).await;
    assert!(file.contains("Version 2 vom "));

    // Das Token steht nirgends in der Datenbank, auch nicht im Protokoll.
    let stored: Vec<(String,)> = sqlx::query_as(
        "SELECT token_hash FROM download_links UNION ALL SELECT text FROM audit_log",
    )
    .fetch_all(&portal.pool)
    .await
    .unwrap();
    assert!(stored.iter().all(|(text,)| !text.contains(token)));

    // Unbekannt, widerrufen, abgelaufen, archiviert: keine Datei.
    assert_eq!(
        device(&portal, "/p/erfunden/profil.mobileconfig").await.0,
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
    for path in [page.clone(), format!("{page}/profil.mobileconfig")] {
        let (status, body) = device(&portal, &path).await;
        assert_eq!(status, StatusCode::GONE);
        assert!(body.contains("zurückgezogen") && !body.contains(PASSWORD));
    }
    assert_eq!(
        device(&portal, &second).await.0,
        StatusCode::OK,
        "andere Links bleiben gültig"
    );
    sqlx::query("UPDATE download_links SET expires_at = 1 WHERE id = ?")
        .bind(second_id)
        .execute(&portal.pool)
        .await
        .unwrap();
    assert_eq!(
        device(&portal, &format!("{second}/profil.mobileconfig"))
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
        device(&portal, &format!("{third}/profil.mobileconfig"))
            .await
            .0,
        StatusCode::GONE
    );
}

#[tokio::test]
async fn einmaliger_link_gilt_fuer_genau_einen_abruf() {
    let portal = setup().await;
    let id = published(&portal, "Einmal").await;
    let (_, page) = new_link(&portal, id, true).await;
    // Die Seite ansehen verbraucht ihn nicht.
    assert_eq!(device(&portal, &page).await.0, StatusCode::OK);
    assert_eq!(device(&portal, &page).await.0, StatusCode::OK);
    assert_eq!(
        device(&portal, &format!("{page}/profil.mobileconfig"))
            .await
            .0,
        StatusCode::OK
    );
    let (status, body) = device(&portal, &format!("{page}/profil.mobileconfig")).await;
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
async fn leser_sehen_nur_freigegebenes() {
    let portal = setup().await;
    let a = published(&portal, "Profil A").await;
    let b = published(&portal, "Profil B").await;
    let draft = portal.new_profile("Nur Entwurf").await;
    let reader = login_as(&portal.pool, "leser", Role::Reader).await;
    let (reader_id,): (i64,) = sqlx::query_as("SELECT id FROM users WHERE subject = 'leser'")
        .fetch_one(&portal.pool)
        .await
        .unwrap();

    let as_reader = async |path: &str| {
        let (status, bytes) = portal.raw(Method::GET, path, Some(&reader), None).await;
        (status, String::from_utf8_lossy(&bytes).into_owned())
    };
    let names = async || {
        let (_, body) = as_reader("/api/shared").await;
        let list: Value = serde_json::from_str(&body).unwrap();
        list.as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };

    // Ohne Freigabe: nichts zu sehen, und ein geratener Abruf sieht aus wie „gibt es nicht“.
    assert!(names().await.is_empty());
    assert_eq!(
        as_reader(&format!("/api/shared/{a}/download")).await.0,
        StatusCode::NOT_FOUND
    );

    // Verwaltung bleibt Admins vorbehalten.
    for (method, path) in [
        (Method::GET, format!("/api/profiles/{a}/links")),
        (Method::POST, format!("/api/profiles/{a}/links")),
        (Method::GET, format!("/api/profiles/{a}/grants")),
        (Method::PUT, format!("/api/profiles/{a}/grants")),
        (Method::PUT, format!("/api/users/{reader_id}")),
        (Method::GET, "/api/audit".to_owned()),
    ] {
        let body =
            json!({ "user_ids": [reader_id], "all_profiles": true, "label": "x", "hours": 24 });
        let (status, _) = portal
            .raw(method.clone(), &path, Some(&reader), Some(body))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
    }

    // Einzeln freigeben.
    let grants = portal
        .ok(
            Method::PUT,
            &format!("/api/profiles/{a}/grants"),
            Some(json!({ "user_ids": [reader_id, 999] })),
        )
        .await;
    assert_eq!(
        grants,
        json!([{ "user_id": reader_id, "name": "leser", "email": null, "granted": true, "all_profiles": false, "variant_id": null }])
    );
    assert_eq!(names().await, ["Profil A"]);
    let (status, file) = as_reader(&format!("/api/shared/{a}/download")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(file.contains(PASSWORD));
    assert_eq!(
        as_reader(&format!("/api/shared/{b}/download")).await.0,
        StatusCode::NOT_FOUND
    );
    // Die Verwaltungsansicht und alte Versionen bleiben auch mit Freigabe gesperrt.
    assert_eq!(
        as_reader(&format!("/api/profiles/{a}")).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        as_reader(&format!("/api/profiles/{a}/versions/1/download"))
            .await
            .0,
        StatusCode::FORBIDDEN
    );

    // „Alle Profile“: alles Veröffentlichte, aber keine Entwürfe und nichts Archiviertes.
    assert_eq!(
        portal
            .call(
                Method::PUT,
                &format!("/api/users/{reader_id}"),
                Some(json!({ "all_profiles": true }))
            )
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(names().await, ["Profil A", "Profil B"]);
    assert_eq!(
        as_reader(&format!("/api/shared/{draft}/download")).await.0,
        StatusCode::NOT_FOUND
    );
    portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{b}/archive"),
            Some(json!({ "archived": true })),
        )
        .await;
    assert_eq!(names().await, ["Profil A"]);
    assert_eq!(
        as_reader(&format!("/api/shared/{b}/download")).await.0,
        StatusCode::NOT_FOUND
    );

    // Entziehen wirkt sofort.
    portal
        .ok(
            Method::PUT,
            &format!("/api/users/{reader_id}"),
            Some(json!({ "all_profiles": false })),
        )
        .await;
    portal
        .ok(
            Method::PUT,
            &format!("/api/profiles/{a}/grants"),
            Some(json!({ "user_ids": [] })),
        )
        .await;
    assert!(names().await.is_empty());
    assert_eq!(
        as_reader(&format!("/api/shared/{a}/download")).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn protokoll_nennt_handlungen_aber_keine_geheimnisse() {
    let portal = setup().await;
    let id = published(&portal, "Mail").await;
    let (link_id, page) = new_link(&portal, id, false).await;
    device(&portal, &format!("{page}/profil.mobileconfig")).await;
    portal.download(id, 1).await;
    portal
        .ok(
            Method::DELETE,
            &format!("/api/profiles/{id}/links/{link_id}"),
            None,
        )
        .await;
    let fresh = portal.new_profile("Versuch").await;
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
        ("admin", "Profil angelegt"),
        ("admin", "Inhalt hinzugefügt: Mail-Konto: Privat"),
        ("admin", "Version 1 veröffentlicht"),
        ("admin", "Link „Erikas iPhone“ angelegt, gültig bis "),
        (
            "Gerät (Link)",
            "Version 1 über Link „Erikas iPhone“ geladen",
        ),
        ("admin", "Version 1 als Datei geladen"),
        ("admin", "Link „Erikas iPhone“ widerrufen"),
        ("admin", "Profil angelegt"),
        ("admin", "Profil „Versuch“ gelöscht"),
    ];
    assert_eq!(texts.len(), expected.len(), "{texts:?}");
    for ((actor, text), (want_actor, want_text)) in texts.iter().zip(expected) {
        assert_eq!(*actor, want_actor);
        assert!(text.starts_with(want_text), "{text}");
    }
    assert!(!log.to_string().contains(PASSWORD));

    // Nach Profil gefiltert fehlen die Einträge des anderen Profils.
    let only = portal
        .ok(Method::GET, &format!("/api/audit?profile_id={id}"), None)
        .await;
    assert_eq!(only.as_array().unwrap().len(), 7);
}
