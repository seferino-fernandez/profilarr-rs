//! Stdout failures must not bypass a command's exit policy.

use std::io;

use profilarr_core::Method;
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use serde_json::json;

use crate::common::{fixture, fixture_with, run_failing};

fn broken_pipe() -> io::Error {
    io::Error::from(io::ErrorKind::BrokenPipe)
}

/// `ENOSPC`, what a write to `/dev/full` fails with.
#[cfg(unix)]
fn disk_full() -> io::Error {
    io::Error::from_raw_os_error(28)
}

fn assert_exit(actual: std::process::ExitCode, expected: u8) {
    assert_eq!(
        format!("{actual:?}"),
        format!("{:?}", std::process::ExitCode::from(expected))
    );
}

#[test]
fn health_keeps_its_exit_status_when_stdout_is_closed() {
    for status in ["healthy", "degraded", "unhealthy"] {
        let upstream = InMemory::new();
        let http_status = if status == "unhealthy" {
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::OK
        };
        upstream.respond(
            Method::GET,
            "/api/v1/health",
            Canned::status(http_status).with_json(&fixture_with(
                "get_health",
                "/status",
                json!(status),
            )),
        );
        for format in ["table", "json", "csv"] {
            let (code, err) = run_failing(&["--output", format, "health"], &upstream, broken_pipe);
            if status == "unhealthy" {
                assert_exit(code, 3);
                assert_eq!(err, "profilarr: Profilarr reports status unhealthy\n");
            } else {
                assert_exit(code, 0);
                assert_eq!(err, "");
            }
        }
        assert_eq!(upstream.requests().len(), 3);
    }
}

fn data_upstream() -> InMemory {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&fixture("list_arr_instances")),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/openapi.json",
        Canned::json(&fixture("get_open_api_spec")),
    );
    upstream
}

const DATA_COMMANDS: [[&str; 4]; 6] = [
    ["--output", "csv", "arr-instances", "list"],
    ["--output", "table", "arr-instances", "list"],
    ["--output", "json", "arr-instances", "list"],
    ["--output", "table", "system", "openapi"],
    ["--output", "json", "system", "openapi"],
    ["--output", "csv", "system", "openapi"],
];

#[test]
fn data_and_openapi_closed_pipe_are_successful() {
    let upstream = data_upstream();
    for args in DATA_COMMANDS {
        let (code, err) = run_failing(&args, &upstream, broken_pipe);
        assert_exit(code, 0);
        assert_eq!(err, "", "{args:?}");
    }
}

#[cfg(unix)]
#[test]
fn full_stdout_is_an_error_for_data_and_openapi() {
    let upstream = data_upstream();
    for args in DATA_COMMANDS {
        let (code, err) = run_failing(&args, &upstream, disk_full);
        assert_exit(code, 1);
        assert!(err.starts_with("profilarr: "), "{err}");
        assert!(err.contains("No space left on device"), "{err}");
    }
}
