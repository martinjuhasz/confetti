//! What a script or an agent needs to drive conf:etti, served by the instance itself:
//! the guide (`docs/API.md`) and the description of every endpoint, generated from the handlers.

use std::sync::Arc;

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
    routing::get,
};
use utoipa::{
    Modify, OpenApi,
    openapi::{
        self, Content, Ref, RefOr, ResponseBuilder,
        path::Operation,
        security::{Http, HttpAuthScheme, SecurityRequirement, SecurityScheme},
    },
};

use crate::{AppState, error::ErrorBody};

const GUIDE: &str = include_str!("../docs/API.md");

#[derive(OpenApi)]
#[openapi(
    info(
        title = "conf:etti",
        description = "Create iOS configuration profiles, publish versions and hand out links. \
            The guide with a complete run is at `/api/docs`."
    ),
    components(schemas(ErrorBody)),
    modifiers(&Token),
    security(("token" = [])),
    tags(
        (name = "General"),
        (name = "Profiles"),
        (name = "Payloads", description = "The contents of the draft of a profile."),
        (name = "Web clips"),
        (name = "Placeholders and variants", description = "One profile in several forms: `{{key}}` in a \
            text or secret field, and a set of values per variant."),
        (name = "Versions", description = "Publishing turns the draft into the next immutable version."),
        (name = "Links", description = "How a profile reaches a device."),
        (name = "Tokens", description = "Managed in the interface only."),
    )
)]
struct Base;

struct Token;

impl Modify for Token {
    fn modify(&self, api: &mut openapi::OpenApi) {
        let mut scheme = Http::new(HttpAuthScheme::Bearer);
        scheme.description = Some(
            "An API token, created in the interface under “API tokens”: `Authorization: Bearer confetti_…`."
                .into(),
        );
        api.components
            .get_or_insert_default()
            .add_security_scheme("token", SecurityScheme::Http(scheme));
    }
}

pub fn base() -> openapi::OpenApi {
    Base::openapi()
}

fn error(description: &str) -> RefOr<openapi::Response> {
    ResponseBuilder::new()
        .description(description)
        .content(
            "application/json",
            Content::new(Some(Ref::from_schema_name("Error"))),
        )
        .build()
        .into()
}

/// The errors every endpoint of its shape can answer with, so that no handler has to list them.
fn common_errors(path: &str, operation: &mut Operation) {
    let responses = &mut operation.responses.responses;
    // `security(())` on a handler: the one empty requirement means that nothing is required.
    let public = operation
        .security
        .as_ref()
        .is_some_and(|s| s.iter().all(|r| *r == SecurityRequirement::default()));
    if !public {
        responses
            .entry("401".into())
            .or_insert_with(|| error("No token or session, or the token is wrong or revoked"));
    }
    if path.contains('{') {
        responses
            .entry("404".into())
            .or_insert_with(|| error("No such profile, payload, variant, version, link or token"));
    }
    if operation.request_body.is_some() {
        responses
            .entry("422".into())
            .or_insert_with(|| error("Invalid input; `fields` names every problem"));
    }
}

/// `/api/openapi.json` and `/api/docs`. Both need no token: they describe the software, not its data.
pub fn routes(mut description: openapi::OpenApi) -> Router<AppState> {
    for (path, item) in &mut description.paths.paths {
        for operation in [
            &mut item.get,
            &mut item.put,
            &mut item.post,
            &mut item.delete,
        ]
        .into_iter()
        .flatten()
        {
            common_errors(path, operation);
        }
    }
    let json: Arc<str> = description
        .to_json()
        .expect("the API description is plain data")
        .into();
    Router::new()
        .route(
            "/api/openapi.json",
            get(move || {
                let json = json.clone();
                async move { text("application/json", json.to_string()) }
            }),
        )
        .route(
            "/api/docs",
            get(|| async { text("text/markdown; charset=utf-8", GUIDE.to_owned()) }),
        )
}

fn text(content_type: &'static str, body: String) -> Response {
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}
