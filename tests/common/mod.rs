//! Shared scaffolding of the tests that go through the router chain.
#![allow(dead_code)]

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use confetti::{
    AppState, app,
    config::{Config, OidcConfig, parse_public_url},
    crypto::MasterKey,
    db, session, users,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tower::ServiceExt;

pub const ORIGIN: &str = "https://confetti.example.org";
pub const PASSWORD: &str = "Pl4intext-Password";

pub struct Portal {
    pub app: Router,
    pub pool: SqlitePool,
    pub admin: String,
}

pub async fn setup() -> Portal {
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        data_dir: "unused".into(),
        public_url: parse_public_url(ORIGIN).unwrap(),
        master_key: MasterKey::random(),
        oidc: OidcConfig {
            issuer: "http://127.0.0.1:1".into(),
            client_id: "confetti".into(),
            client_secret: None,
            scopes: vec!["openid".into()],
            groups_claim: "groups".into(),
            admin_group: "confetti-admins".into(),
        },
    };
    let pool = db::open_in_memory().await.unwrap();
    let app = app(AppState::new(config, pool.clone()).unwrap());
    let admin = login_as(&pool, "admin").await;
    Portal { app, pool, admin }
}

pub async fn login_as(pool: &SqlitePool, subject: &str) -> String {
    let user = users::upsert_on_login(pool, subject, subject, None)
        .await
        .unwrap();
    let token = session::create(pool, user.id).await.unwrap();
    // Over HTTPS the cookie carries the `__Host-` prefix.
    format!("__Host-confetti_session={token}")
}

impl Portal {
    pub async fn raw(
        &self,
        method: Method,
        path: &str,
        cookie: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::ORIGIN, ORIGIN);
        // A value starting with "Bearer " is sent as an API token instead of a cookie.
        if let Some(cookie) = cookie {
            request = if cookie.starts_with("Bearer ") {
                request.header(header::AUTHORIZATION, cookie)
            } else {
                request.header(header::COOKIE, cookie)
            };
        }
        let request = match body {
            Some(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            None => request.body(Body::empty()),
        }
        .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (
            status,
            response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
    }

    /// Request as admin; returns status and JSON (or `null` for an empty body).
    pub async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (status, bytes) = self.raw(method, path, Some(&self.admin), body).await;
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub async fn ok(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (status, json) = self.call(method, path, body).await;
        assert!(status.is_success(), "{path}: {status} {json}");
        json
    }

    pub async fn new_profile(&self, name: &str) -> i64 {
        let profile = self
            .ok(Method::POST, "/api/profiles", Some(json!({ "name": name })))
            .await;
        profile["id"].as_i64().unwrap()
    }

    pub async fn download(&self, id: i64, number: i64) -> plist::Dictionary {
        let (status, bytes) = self
            .raw(
                Method::GET,
                &format!("/api/profiles/{id}/versions/{number}/download"),
                Some(&self.admin),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        plist::from_bytes::<plist::Value>(&bytes)
            .unwrap()
            .into_dictionary()
            .unwrap()
    }
}

pub fn mail(password: &str) -> Value {
    json!({
        "kind": "mail",
        "fields": {
            "description": "Private", "email": "person@example.org",
            "in_host": "imap.example.org", "in_port": 993, "in_username": "person",
            "out_host": "smtp.example.org", "out_port": 587, "out_username": "person"
        },
        "secrets": { "in_password": password }
    })
}

pub fn first_payload(profile: &plist::Dictionary) -> &plist::Dictionary {
    profile["PayloadContent"].as_array().unwrap()[0]
        .as_dictionary()
        .unwrap()
}
