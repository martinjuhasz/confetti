//! Fetching the icon of a website, against a small web server on this machine.

mod common;

use std::{io::Cursor, time::Duration};

use axum::{
    Router,
    http::{HeaderMap, Method, StatusCode, header},
    response::{Html, IntoResponse, Redirect},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use common::*;
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const RED: [u8; 4] = [200, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 200, 255];

fn picture(edge: u32, colour: [u8; 4], format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    RgbaImage::from_pixel(edge, edge, Rgba(colour))
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

fn png(edge: u32, colour: [u8; 4]) -> Vec<u8> {
    picture(edge, colour, ImageFormat::Png)
}

/// Serves the site on a free port and returns its address.
async fn serve(site: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, site).await.unwrap() });
    format!("http://{address}")
}

async fn fetch(url: &str) -> (StatusCode, Value) {
    let portal = setup().await;
    portal
        .call(
            Method::POST,
            "/api/web-clip-icon",
            Some(json!({ "url": url })),
        )
        .await
}

/// Edge length, colour in the middle and path of the icon that is expected to be found.
async fn found(url: &str) -> (u32, [u8; 4], String) {
    let (status, icon) = fetch(url).await;
    assert_eq!(status, StatusCode::OK, "{icon}");
    let bytes = STANDARD.decode(icon["data"].as_str().unwrap()).unwrap();
    let image = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
        .unwrap()
        .to_rgba8();
    assert_eq!(icon["width"], image.width());
    assert_eq!(icon["height"], image.height());
    let edge = image.width();
    let source = url::Url::parse(icon["source"].as_str().unwrap()).unwrap();
    (
        edge,
        image.get_pixel(edge / 2, edge / 2).0,
        source.path().to_owned(),
    )
}

async fn problem(url: &str) -> String {
    let (status, body) = fetch(url).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"][0]["field"], "url");
    body["fields"][0]["message"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn only_with_login() {
    let portal = setup().await;
    let body = Some(json!({ "url": "http://127.0.0.1:1/" }));
    let (status, _) = portal
        .raw(Method::POST, "/api/web-clip-icon", None, body)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn touch_icon_wins_and_fits_the_payload() {
    let site = serve(
        Router::new()
            .route(
                "/app/",
                get(|| async {
                    Html(
                        r#"<link rel="icon" sizes="512x512" href="/favicon.png">
                           <link rel="apple-touch-icon" href="touch.png">"#,
                    )
                }),
            )
            .route("/app/touch.png", get(|| async { png(512, RED) }))
            .route("/favicon.png", get(|| async { png(512, BLUE) })),
    )
    .await;
    let url = format!("{site}/app/");
    assert_eq!(found(&url).await, (180, RED, "/app/touch.png".into()));

    let portal = setup().await;
    let icon = portal
        .ok(
            Method::POST,
            "/api/web-clip-icon",
            Some(json!({ "url": url })),
        )
        .await;
    assert_eq!(icon["name"], "127.0.0.1.png");
    let id = portal.new_profile("Clips").await;
    portal
        .ok(
            Method::POST,
            &format!("/api/profiles/{id}/payloads"),
            Some(json!({ "kind": "web_clip", "fields": {
                "label": "App", "url": url, "icon": { "name": icon["name"], "data": icon["data"] }
            } })),
        )
        .await;
}

/// A site with a touch icon and a manifest that names `/mask.png` and `/any.png`.
async fn with_maskable(mask: Vec<u8>) -> String {
    let page =
        r#"<link rel="apple-touch-icon" href="/touch.png"><link rel="manifest" href="/m.json">"#;
    let manifest = r#"{"icons":[
        {"src":"/any.png","sizes":"512x512"},
        {"src":"/mask.png","sizes":"512x512","purpose":"maskable"}
    ]}"#;
    serve(
        Router::new()
            .route("/", get(move || async move { Html(page) }))
            .route("/m.json", get(move || async move { manifest }))
            .route("/touch.png", get(|| async { png(180, RED) }))
            .route("/any.png", get(|| async { png(512, RED) }))
            .route("/mask.png", get(move || async move { mask })),
    )
    .await
}

#[tokio::test]
async fn opaque_maskable_icon_wins_over_the_touch_icon() {
    let site = with_maskable(png(512, BLUE)).await;
    assert_eq!(found(&site).await, (180, BLUE, "/mask.png".into()));
}

#[tokio::test]
async fn transparent_or_small_maskable_icon_does_not() {
    for mask in [png(512, [0, 0, 200, 100]), png(48, BLUE)] {
        let site = with_maskable(mask).await;
        assert_eq!(found(&site).await, (180, RED, "/touch.png".into()));
    }
}

#[tokio::test]
async fn html_instead_of_an_image_is_skipped() {
    // A single-page app answers every path with its page and status 200.
    let site = serve(
        Router::new()
            .route(
                "/manifest.json",
                get(|| async { r#"{"icons":[{"src":"/192.png","sizes":"192x192"}]}"# }),
            )
            .route("/192.png", get(|| async { png(192, BLUE) }))
            .fallback(|| async { Html(r#"<link rel="manifest" href="/manifest.json">"#) }),
    )
    .await;
    assert_eq!(found(&site).await, (180, BLUE, "/192.png".into()));
}

#[tokio::test]
async fn small_icons_are_the_last_resort() {
    let site = serve(
        Router::new()
            .route(
                "/",
                get(|| async { Html(r#"<link rel="icon" href="/16.png">"#) }),
            )
            .route("/16.png", get(|| async { png(16, RED) }))
            .route(
                "/favicon.ico",
                get(|| async { picture(48, BLUE, ImageFormat::Ico) }),
            ),
    )
    .await;
    assert_eq!(found(&site).await, (48, BLUE, "/favicon.ico".into()));
}

#[tokio::test]
async fn error_page_still_leaves_the_fixed_paths() {
    let site = serve(
        Router::new()
            .route(
                "/",
                get(|| async {
                    let page = Html(r#"<link rel="apple-touch-icon" href="/proxy.png">"#);
                    (StatusCode::FORBIDDEN, page)
                }),
            )
            .route("/proxy.png", get(|| async { png(180, RED) }))
            .route("/apple-touch-icon.png", get(|| async { png(180, BLUE) })),
    )
    .await;
    assert_eq!(
        found(&site).await,
        (180, BLUE, "/apple-touch-icon.png".into())
    );
}

#[tokio::test]
async fn redirects_are_followed_but_not_forever() {
    let target = serve(
        Router::new()
            .route(
                "/login/",
                get(|| async { Html(r#"<link rel="apple-touch-icon" href="t.png">"#) }),
            )
            .route("/login/t.png", get(|| async { png(180, RED) })),
    )
    .await;
    let to = format!("{target}/login/");
    let site = serve(
        Router::new()
            .route(
                "/",
                get(move || {
                    let to = to.clone();
                    async move { Redirect::temporary(&to) }
                }),
            )
            .route("/loop", get(|| async { Redirect::temporary("/loop") })),
    )
    .await;
    assert_eq!(found(&site).await, (180, RED, "/login/t.png".into()));
    let (_, icon) = fetch(&site).await;
    assert!(icon["source"].as_str().unwrap().starts_with(&target));

    assert!(
        problem(&format!("{site}/loop"))
            .await
            .contains("cannot reach")
    );
}

#[tokio::test]
async fn credentials_in_the_address_stay_here() {
    async fn page(headers: HeaderMap) -> impl IntoResponse {
        assert!(!headers.contains_key(header::AUTHORIZATION));
        Html(r#"<link rel="icon" href="/i.png">"#)
    }
    let site = serve(
        Router::new()
            .route("/", get(page))
            .route("/i.png", get(|| async { png(180, RED) })),
    )
    .await;
    let (status, icon) = fetch(&site.replace("http://", "http://robin:secret@")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!icon.to_string().contains("secret"));
}

#[tokio::test]
async fn oversized_and_unsuitable_files_are_refused() {
    let site = serve(
        Router::new()
            .route(
                "/",
                get(|| async { Html(r#"<link rel="apple-touch-icon" href="/big.png">"#) }),
            )
            .route(
                "/big.png",
                get(|| async {
                    let mut file = png(180, RED);
                    file.resize(3 * 1024 * 1024, 0);
                    file
                }),
            ),
    )
    .await;
    assert!(problem(&site).await.contains("No usable icon"));
}

#[tokio::test]
async fn bad_addresses_are_explained() {
    for (url, expected) in [
        ("", "Full address"),
        ("example.org", "Full address"),
        ("file:///etc/passwd", "Full address"),
        ("https://example.org/{{user}}", "placeholder"),
        ("http://127.0.0.1:1/", "cannot reach"),
    ] {
        let message = problem(url).await;
        assert!(message.contains(expected), "{url}: {message}");
    }
}

#[tokio::test]
async fn a_silent_server_does_not_block_forever() {
    let site = serve(Router::new().route(
        "/",
        get(|| async { tokio::time::sleep(Duration::from_secs(60)).await }),
    ))
    .await;
    let answer = tokio::time::timeout(Duration::from_secs(10), problem(&site)).await;
    assert!(answer.unwrap().contains("cannot reach"));
}

#[tokio::test]
async fn a_page_that_stalls_after_its_head_is_enough() {
    let page = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let icons = serve(Router::new().route("/i.png", get(|| async { png(180, RED) }))).await;
    let site = format!("http://{}", page.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut socket, _) = page.accept().await.unwrap();
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-length: 9999\r\n\r\n<link rel=apple-touch-icon href={icons}/i.png>"
        );
        // The request has to be read first, otherwise closing the socket could drop the answer.
        let _ = socket.read(&mut [0; 4096]).await;
        socket.write_all(head.as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_secs(60)).await;
    });
    assert_eq!(found(&site).await, (180, RED, "/i.png".into()));
}
