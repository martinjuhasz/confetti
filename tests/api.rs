//! Checks sessions, sign-in and the same-origin protection through the real router chain.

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
    db, session, users,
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
            // Port 1 accepts no connections: the provider is "unreachable" in these tests.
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

/// Creates a user with a session and returns the cookie header.
async fn login_as(pool: &SqlitePool, subject: &str) -> String {
    let user = users::upsert_on_login(pool, subject, subject, None)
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
async fn healthz_answers_with_security_headers() {
    let (app, _) = setup().await;
    let (status, headers, body) = send(&app, get("/healthz", None)).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "ok"));
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["x-frame-options"], "DENY");
}

#[tokio::test]
async fn without_session_401() {
    let (app, _) = setup().await;
    for path in ["/api/me", "/api/profiles", "/api/audit"] {
        let (status, _, body) = send(&app, get(path, None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        assert!(body.contains("unauthorized"));
    }
    let (status, _, _) = send(&app, get("/api/me", Some("mopo_session=invented"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn me_returns_the_user() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "alex").await;
    let (status, _, body) = send(&app, get("/api/me", Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["name"].as_str(), Some("alex"));
    assert!(json.get("role").is_none(), "roles no longer exist");
    assert!(
        json.get("subject").is_none(),
        "the provider's subject stays internal"
    );
}

#[tokio::test]
async fn expired_session_is_not_valid() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "alex").await;
    sqlx::query("UPDATE sessions SET expires_at = ?")
        .bind(db::now() - 1)
        .execute(&pool)
        .await
        .unwrap();
    let (status, _, _) = send(&app, get("/api/me", Some(&cookie))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// The former user list and everything for readers no longer exist.
#[tokio::test]
async fn reader_endpoints_are_gone() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "alex").await;
    for path in [
        "/api/users",
        "/api/shared",
        "/api/shared/1/download",
        "/api/profiles/1/grants",
    ] {
        let (status, _, _) = send(&app, get(path, Some(&cookie))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn logout_ends_the_session() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "alex").await;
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
async fn state_changing_requests_from_other_sites_are_rejected() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "alex").await;
    let post = |name: &'static str, value: &'static str| {
        Request::post("/auth/logout")
            .header(header::COOKIE, &cookie)
            .header(name, value)
            .body(Body::empty())
            .unwrap()
    };
    let (status, _, _) = send(&app, post("origin", "https://evil.example")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = send(&app, post("sec-fetch-site", "cross-site")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // The session survived both attempts.
    let (status, _, _) = send(&app, get("/api/me", Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn callback_without_pending_login_creates_no_session() {
    let (app, pool) = setup().await;
    let request = Request::get("/auth/callback?code=abc&state=xyz")
        .header(header::COOKIE, "mopo_login=xyz")
        .body(Body::empty())
        .unwrap();
    let (status, headers, _) = send(&app, request).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/?error=login");
    // Likewise without a matching cookie.
    let (_, headers, _) = send(&app, get("/auth/callback?code=abc&state=xyz", None)).await;
    assert_eq!(headers[header::LOCATION], "/?error=login");
    let (sessions,): (i64,) = sqlx::query_as("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

#[tokio::test]
async fn login_with_unreachable_provider_ends_with_a_notice() {
    let (app, _) = setup().await;
    let (status, headers, _) = send(&app, get("/auth/login", None)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/?error=provider");
}

#[tokio::test]
async fn unknown_api_paths_are_404_and_not_the_interface() {
    let (app, _) = setup().await;
    let (status, _, body) = send(&app, get("/api/does-not-exist", None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("not_found"));
}

/// The switch to "admins only" must not leave a former reader with an admin session.
#[tokio::test]
async fn migration_removes_readers_and_their_sessions() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    for sql in [
        "PRAGMA foreign_keys = ON",
        include_str!("../migrations/0001_init.sql"),
        include_str!("../migrations/0002_profiles.sql"),
        include_str!("../migrations/0003_delivery.sql"),
        include_str!("../migrations/0004_profile_options.sql"),
        include_str!("../migrations/0005_variants.sql"),
        "INSERT INTO users (id, subject, name, role, created_at, last_login_at) VALUES
            (1, 'a', 'Boss', 'admin', 0, 0), (2, 'l', 'Reader', 'reader', 0, 0);
         INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES
            ('ha', 1, 0, 9999999999), ('hl', 2, 0, 9999999999);
         INSERT INTO profiles (id, name, identifier, uuid, created_at, updated_at) VALUES (1, 'P', 'i', 'u', 0, 0);
         INSERT INTO profile_grants (profile_id, user_id) VALUES (1, 2);",
        include_str!("../migrations/0006_admins_only.sql"),
    ] {
        sqlx::raw_sql(sql).execute(&pool).await.unwrap();
    }
    let users: Vec<(String,)> = sqlx::query_as("SELECT name FROM users")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(users, [("Boss".to_owned(),)]);
    let sessions: Vec<(String,)> = sqlx::query_as("SELECT token_hash FROM sessions")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, [("ha".to_owned(),)]);
}

/// The interface asks for language and version before anyone is signed in.
#[tokio::test]
async fn meta_is_public_and_names_language_and_version() {
    let (app, _) = setup().await;
    let (status, _, body) = send(&app, get("/api/meta", None)).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["lang"], "en");
    assert!(!json["version"].as_str().unwrap().is_empty());
}
