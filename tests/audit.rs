//! The audit trail in the log.
//!
//! This file holds a single test on purpose: the log is captured through a thread-local subscriber,
//! and tests running in parallel in the same binary would decide whether the log lines are emitted at all.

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

/// Collects what the service logs during a test.
#[derive(Clone, Default)]
struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// The audit trail is log output: one line per action, naming the actor, and never a secret.
#[tokio::test]
async fn audit_lines_name_actions_but_no_secrets() {
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_env_filter("warn,confetti::audit=info")
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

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

    let log = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    let lines: Vec<&str> = log.lines().collect();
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
    assert_eq!(lines.len(), expected.len(), "{log}");
    for (line, (actor, text)) in lines.iter().zip(expected) {
        assert!(line.contains("INFO confetti::audit"), "{line}");
        assert!(line.contains(&format!("actor=\"{actor}\"")), "{line}");
        assert!(line.contains(text), "{line}");
    }
    assert!(!log.contains(PASSWORD));
    // Neither the token of the link nor its address is logged.
    assert!(!log.contains(page.trim_start_matches("/p/")));
}
