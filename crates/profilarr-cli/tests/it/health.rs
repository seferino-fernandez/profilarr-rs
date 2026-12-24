//! `profilarr health` output and exit codes.

use profilarr_cli::{Prebuilt, run_with_client};
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use profilarr_core::{Method, ProfilarrClient};
use serde_json::{Value, json};

use crate::common::http::OneShot;
use crate::common::{Ran, argv, env, fixture_with, isolated_env, run, run_env};

fn health(status: &str) -> Value {
    fixture_with("get_health", "/status", json!(status))
}

/// An upstream answering health with HTTP `code` and `status`.
fn health_upstream(code: StatusCode, status: &str) -> InMemory {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::status(code).with_json(&health(status)),
    );
    upstream
}

#[test]
fn unhealthy_prints_report_and_exits_3() {
    let upstream = health_upstream(StatusCode::SERVICE_UNAVAILABLE, "unhealthy");
    let ran = run(&["--output", "json", "health"], &upstream);
    ran.assert_code(3);
    let value: Value = serde_json::from_str(&ran.out).unwrap();
    assert_eq!(value["status"], "unhealthy");
    assert_eq!(value["timestamp"], "2026-07-21T12:00:00Z");
    assert_eq!(ran.err, "profilarr: Profilarr reports status unhealthy\n");
}

#[test]
fn unhealthy_table_still_prints_report() {
    let upstream = health_upstream(StatusCode::SERVICE_UNAVAILABLE, "unhealthy");
    let ran = run(&["health"], &upstream);
    ran.assert_code(3);
    assert!(ran.out.contains("unhealthy"), "{}", ran.out);
    assert!(
        ran.err.contains("Profilarr reports status unhealthy"),
        "{}",
        ran.err
    );
}

#[test]
fn healthy_and_degraded_exit_0() {
    for status in ["healthy", "degraded"] {
        let ran = run(&["health"], &health_upstream(StatusCode::OK, status));
        ran.assert_code(0);
        assert!(ran.out.contains(status), "{}", ran.out);
    }
}

/// Runs `health` with no API key configured against `server`.
#[expect(clippy::unwrap_used, reason = "test setup must create a directory")]
fn keyless_health(server: &OneShot) -> Ran {
    let directory = tempfile::tempdir().unwrap();
    run_env(
        &["health"],
        &isolated_env(&directory).with("PROFILARR_BASE_URL", server.url()),
    )
}

#[test]
fn health_without_api_key_succeeds_and_sends_no_key() {
    let server = OneShot::answer("200 OK", &[], &health("healthy").to_string());
    let ran = keyless_health(&server);
    ran.assert_code(0);
    assert!(ran.out.contains("healthy"), "{}", ran.out);
    let request = server.request();
    assert!(request.starts_with("get /api/v1/health "), "{request}");
    assert!(!request.contains("x-api-key"), "{request}");
}

/// Runs `profilarr args...` with a client that has no API key, over `upstream`.
#[expect(
    clippy::unwrap_used,
    reason = "a keyless client over the in-memory transport needs nothing else"
)]
fn run_keyless(args: &[&str], upstream: &InMemory) -> Ran {
    let client = ProfilarrClient::builder()
        .transport(upstream.clone())
        .build()
        .unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_client(
        argv(args),
        Prebuilt::new(client, &env()),
        &mut out,
        &mut err,
        &mut &b""[..],
    );
    Ran::new(code, out, err)
}

#[test]
fn health_without_api_key_exits_3_when_unhealthy() {
    let upstream = health_upstream(StatusCode::SERVICE_UNAVAILABLE, "unhealthy");
    let ran = run_keyless(&["health"], &upstream);
    ran.assert_code(3);
    assert!(ran.out.contains("unhealthy"), "{}", ran.out);
    assert!(
        ran.err.contains("Profilarr reports status unhealthy"),
        "{}",
        ran.err
    );
    assert_eq!(upstream.requests().len(), 1);
}

#[test]
fn status_without_api_key_still_fails_with_missing_key_error() {
    let upstream = InMemory::new();
    upstream.respond(Method::GET, "/api/v1/status", Canned::json(&json!({})));
    let ran = run_keyless(&["status"], &upstream);
    ran.assert_code(1);
    assert!(ran.err.contains("no API key configured"), "{}", ran.err);
    assert_eq!(upstream.requests(), []);
}

#[test]
fn health_reports_unfinished_first_run_setup() {
    let server = OneShot::answer("303 See Other", &[("Location", "/auth/setup")], "");
    let ran = keyless_health(&server);
    ran.assert_code(1);
    assert_eq!(
        ran.err,
        "profilarr: Profilarr has not finished first-run setup (redirected to /auth/setup)\n"
    );
    assert!(server.request().starts_with("get /api/v1/health "));
}
