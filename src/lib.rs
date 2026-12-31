//! conf:etti: a web portal for iOS configuration profiles.

pub mod assets;
pub mod audit;
pub mod auth;
pub mod config;
pub mod crypto;
pub mod db;
mod declarations;
pub mod delivery;
pub mod diff;
pub mod error;
pub mod i18n;
pub mod icons;
pub mod import;
pub mod openapi;
pub mod payloads;
pub mod profiles;
pub mod render;
pub mod session;
pub mod tokens;
pub mod users;
pub mod variants;

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Serialize;
use sqlx::SqlitePool;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    config::Config,
    error::ApiError,
    session::{Cookies, CurrentUser},
    users::User,
};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: SqlitePool,
    pub oidc: Arc<auth::Oidc>,
    pub cookies: Cookies,
    pub icons: icons::Fetcher,
}

impl AppState {
    pub fn new(config: Config, db: SqlitePool) -> anyhow::Result<Self> {
        let oidc = auth::Oidc::new(config.oidc.clone(), config.redirect_url())?;
        let cookies = Cookies::new(config.is_https());
        Ok(Self {
            config: Arc::new(config),
            db,
            oidc: Arc::new(oidc),
            cookies,
            icons: icons::Fetcher::new()?,
        })
    }
}

pub fn app(state: AppState) -> Router {
    let api = OpenApiRouter::new()
        .routes(routes!(meta))
        .routes(routes!(me))
        .merge(profiles::routes())
        .merge(delivery::api_routes())
        .merge(variants::routes())
        .merge(diff::routes())
        .merge(import::routes())
        .merge(tokens::routes())
        .merge(icons::routes())
        .fallback(|| async { ApiError::NotFound });
    // Every route registered through `routes!` lands in the description; there is no second list to maintain.
    let (api, description) = OpenApiRouter::with_openapi(openapi::base())
        .nest("/api", api)
        .split_for_parts();

    Router::new()
        .merge(openapi::routes(description))
        .route("/healthz", get(healthz))
        .route("/auth/login", get(auth::login))
        .route("/auth/callback", get(auth::callback))
        .route("/auth/logout", post(auth::logout))
        .merge(api)
        .merge(delivery::public_routes())
        .fallback(assets::serve)
        .layer(middleware::from_fn_with_state(state.clone(), same_origin))
        .layer(middleware::from_fn(security_headers))
        .with_state(state)
}

async fn healthz(State(state): State<AppState>) -> Result<&'static str, ApiError> {
    sqlx::query("SELECT 1").execute(&state.db).await?;
    Ok("ok")
}

#[derive(Serialize, utoipa::ToSchema)]
struct Meta {
    /// Language of the instance: `en` or `de`.
    lang: &'static str,
    version: &'static str,
}

/// Language and version of the instance. Needs no token.
#[utoipa::path(get, path = "/meta", tag = "General", security(()), responses(
    (status = 200, description = "Language and version", body = Meta)
))]
async fn meta() -> Json<Meta> {
    Json(Meta {
        lang: i18n::lang().code(),
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// The signed-in user or, for a token, the user who created it. Suits as a test of the connection.
#[utoipa::path(get, path = "/me", tag = "General", responses(
    (status = 200, description = "The user", body = User)
))]
async fn me(CurrentUser(user): CurrentUser) -> Json<User> {
    Json(user)
}

/// Changing requests only from our own pages (CSRF protection, on top of `SameSite=Lax`).
async fn same_origin(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let safe = matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    if !safe {
        let headers = request.headers();
        let text = |name| {
            headers
                .get(name)
                .and_then(|v: &HeaderValue| v.to_str().ok())
        };
        let allowed = match (text("origin"), text("sec-fetch-site")) {
            (Some(origin), _) => origin == state.config.public_origin(),
            (None, Some(site)) => matches!(site, "same-origin" | "none"),
            // Not a browser: there is no foreign cookie that could be abused.
            (None, None) => true,
        };
        if !allowed {
            return (StatusCode::FORBIDDEN, "foreign origin").into_response();
        }
    }
    next.run(request).await
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let h = response.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    response
}
