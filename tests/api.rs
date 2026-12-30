//! Checks sessions, sign-in and the same-origin protection through the real router chain.

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use confetti::{
    AppState, app,
    config::{Config, OidcConfig, parse_public_url},
    crypto::MasterKey,
    db, session, users,
};
use http_body_util::BodyExt;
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
            client_id: "confetti".into(),
            client_secret: None,
            scopes: vec!["openid".into()],
            groups_claim: "groups".into(),
            group: Some("confetti-admins".into()),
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
    format!("confetti_session={token}")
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
    for path in ["/api/me", "/api/profiles", "/api/tokens"] {
        let (status, _, body) = send(&app, get(path, None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        assert!(body.contains("unauthorized"));
    }
    let (status, _, _) = send(&app, get("/api/me", Some("confetti_session=invented"))).await;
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

/// Removed parts of the API stay removed: readers, grants and the stored audit log.
#[tokio::test]
async fn removed_endpoints_are_gone() {
    let (app, pool) = setup().await;
    let cookie = login_as(&pool, "alex").await;
    for path in [
        "/api/users",
        "/api/shared",
        "/api/profiles/1/grants",
        "/api/audit",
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
        .header(header::COOKIE, "confetti_login=xyz")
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

/// A script or an agent gets the guide and the description of every endpoint from the instance itself.
#[tokio::test]
async fn the_instance_describes_its_api() {
    let (app, _) = setup().await;
    let (status, headers, guide) = send(&app, get("/api/docs", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/markdown")
    );
    assert!(guide.contains("/api/openapi.json"));

    let (status, _, body) = send(&app, get("/api/openapi.json", None)).await;
    assert_eq!(status, StatusCode::OK);
    let spec: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(spec["info"]["version"], env!("CARGO_PKG_VERSION"));
    let paths = spec["paths"].as_object().unwrap();
    let operations: Vec<(&str, &str, &serde_json::Value)> = paths
        .iter()
        .flat_map(|(path, item)| {
            item.as_object()
                .unwrap()
                .iter()
                .map(move |(method, op)| (method.as_str(), path.as_str(), op))
        })
        .collect();
    assert_eq!(operations.len(), 30, "{:?}", paths.keys());

    for (method, path, op) in &operations {
        let what = format!("{method} {path}");
        assert!(
            op["summary"].as_str().is_some_and(|s| !s.is_empty()),
            "{what}"
        );
        let responses = op["responses"].as_object().unwrap();
        assert_eq!(
            responses.contains_key("401"),
            *path != "/api/meta",
            "{what}"
        );
        assert_eq!(responses.contains_key("404"), path.contains('{'), "{what}");
        assert_eq!(
            responses.contains_key("422"),
            op.get("requestBody").is_some(),
            "{what}"
        );
        // A path parameter the description forgot would be a hole an agent falls into.
        let declared = op["parameters"]
            .as_array()
            .map_or(0, |p| p.iter().filter(|p| p["in"] == "path").count());
        assert_eq!(declared, path.matches('{').count(), "{what}");
    }

    // Every reference points at a schema that exists.
    let schemas = spec["components"]["schemas"].as_object().unwrap();
    for reference in body.split("\"#/components/schemas/").skip(1) {
        let name = reference.split('"').next().unwrap();
        assert!(schemas.contains_key(name), "{name}");
    }
    assert!(schemas["ProfileDetail"].to_string().contains("payloads"));

    // The guide is written by hand: it must not name an endpoint that does not exist.
    for mention in guide.split('`').filter(|m| {
        ["GET /", "POST /", "PUT /", "DELETE /"]
            .iter()
            .any(|p| m.starts_with(p))
    }) {
        let (method, path) = mention.split_once(' ').unwrap();
        let path = path.split('?').next().unwrap();
        if path == "/healthz" {
            continue;
        }
        assert!(
            paths
                .get(path)
                .is_some_and(|item| item.get(method.to_lowercase()).is_some())
                || matches!(path, "/api/docs" | "/api/openapi.json"),
            "the guide mentions {mention}"
        );
    }
}
