//! Prüft Sitzungen, Rollen und den Herkunftsschutz über die echte Router-Kette.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use mopo::{
    AppState, app,
    config::{Config, OidcConfig, parse_public_url},
    crypto::MasterKey,
    db, session,
    users::{self, Role},
};
use sqlx::SqlitePool;
use tower::ServiceExt;

const ORIGIN: &str = "http://localhost:8080";

async fn setup() -> (Router, SqlitePool) {
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        data_dir: "unused".into(),
        public_url: parse_public_url(ORIGIN).unwrap(),
        master_key: MasterKey::random(),
        oidc: OidcConfig {
            // Port 1 nimmt keine Verbindungen an: der Anbieter ist in diesen Tests "nicht erreichbar".
            issuer: "http://127.0.0.1:1".into(),
            client_id: "mopo".into(),
            client_secret: None,
            scopes: vec!["openid".into()],
            groups_claim: "groups".into(),
            admin_group: "mopo-admins".into(),
        },
    };
    let pool = db::open_in_memory().await.unwrap();
    (app(AppState::new(config, pool.clone()).unwrap()), pool)
}

/// Legt einen Nutzer mit Sitzung an und liefert den Cookie-Header.
async fn login_as(pool: &SqlitePool, subject: &str, role: Role) -> String {
    let user = users::upsert_on_login(pool, subject, subject, None, role)
        .await
        .unwrap();
    let token = session::create(pool, user.id).await.unwrap();
    format!("mopo_session={token}")
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, axum::http::HeaderMap, String) {
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    (
        parts.status,
        parts.headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

fn get(path: &str, cookie: Option<&str>) -> Request<Body> {
    let mut request = Request::get(path);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    request.body(Body::empty()).unwrap()
}

#[tokio::test]
async fn healthz_antwortet_mit_schutz_headern() {
    let (app, _) = setup().await;
    let (status, headers, body) = send(&app, get("/healthz", None)).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "ok"));
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["x-frame-options"], "DENY");
}

#[tokio::test]
async fn ohne_sitzung_401() {
    let (app, _) = setup().await;
    for path in ["/api/me", "/api/users"] {
        let (status, _, body) = send(&app, get(path, None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        assert!(body.contains("unauthorized"));
    }
    let (status, _, _) = send(&app, get("/api/me", Some("mopo_session=erfunden"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn me_liefert_nutzer_und_rolle() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "anna", Role::Reader).await;
    let (status, _, body) = send(&app, get("/api/me", Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (json["name"].as_str(), json["role"].as_str()),
        (Some("anna"), Some("reader"))
    );
    assert!(
        json.get("subject").is_none(),
        "die Kennung des Anbieters bleibt intern"
    );
}

#[tokio::test]
async fn nutzerliste_nur_fuer_admins() {
    let (app, pool) = setup().await;
    let reader = login_as(&pool, "leser", Role::Reader).await;
    let admin = login_as(&pool, "chefin", Role::Admin).await;

    let (status, _, body) = send(&app, get("/api/users", Some(&reader))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!body.contains("chefin"));

    let (status, _, body) = send(&app, get("/api/users", Some(&admin))).await;
    assert_eq!(status, StatusCode::OK);
    let list: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    assert_eq!(list.len(), 2);
}

#[tokio::test]
async fn abgelaufene_sitzung_gilt_nicht() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "anna", Role::Admin).await;
    sqlx::query("UPDATE sessions SET expires_at = ?")
        .bind(db::now() - 1)
        .execute(&pool)
        .await
        .unwrap();
    let (status, _, _) = send(&app, get("/api/me", Some(&cookie))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn rolle_folgt_der_letzten_anmeldung() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "anna", Role::Admin).await;
    // Bei der nächsten Anmeldung ist sie nicht mehr in der Admin-Gruppe.
    users::upsert_on_login(&pool, "anna", "anna", None, Role::Reader)
        .await
        .unwrap();
    let (status, _, _) = send(&app, get("/api/users", Some(&cookie))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn abmelden_beendet_die_sitzung() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "anna", Role::Reader).await;
    let logout = Request::post("/auth/logout")
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, ORIGIN)
        .body(Body::empty())
        .unwrap();
    let (status, headers, _) = send(&app, logout).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(
        headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    let (status, _, _) = send(&app, get("/api/me", Some(&cookie))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn aendernde_anfragen_von_fremder_seite_abgelehnt() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "anna", Role::Reader).await;
    let post = |name: &'static str, value: &'static str| {
        Request::post("/auth/logout")
            .header(header::COOKIE, &cookie)
            .header(name, value)
            .body(Body::empty())
            .unwrap()
    };
    let (status, _, _) = send(&app, post("origin", "https://boese.example")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = send(&app, post("sec-fetch-site", "cross-site")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Die Sitzung hat beide Versuche überlebt.
    let (status, _, _) = send(&app, get("/api/me", Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn callback_ohne_laufende_anmeldung_legt_keine_sitzung_an() {
    let (app, pool) = setup().await;
    let request = Request::get("/auth/callback?code=abc&state=xyz")
        .header(header::COOKIE, "mopo_login=xyz")
        .body(Body::empty())
        .unwrap();
    let (status, headers, _) = send(&app, request).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/?fehler=anmeldung");
    // Ohne passendes Cookie ebenso.
    let (_, headers, _) = send(&app, get("/auth/callback?code=abc&state=xyz", None)).await;
    assert_eq!(headers[header::LOCATION], "/?fehler=anmeldung");
    let (sessions,): (i64,) = sqlx::query_as("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

#[tokio::test]
async fn anmeldung_bei_fehlendem_anbieter_endet_mit_hinweis() {
    let (app, _) = setup().await;
    let (status, headers, _) = send(&app, get("/auth/login", None)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/?fehler=anbieter");
}

#[tokio::test]
async fn unbekannte_api_pfade_sind_404_und_keine_oberflaeche() {
    let (app, _) = setup().await;
    let (status, _, body) = send(&app, get("/api/gibt-es-nicht", None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("not_found"));
}
