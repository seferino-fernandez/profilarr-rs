//! The few behaviours that only the `profilarr` process itself has: how it
//! ends on a closed pipe, the completion hook that runs before the library,
//! and what it finds through the process environment, such as the default
//! config file and the system's root certificates.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::common::fixture;
use crate::common::http::OneShot;

/// The binary with a cleared environment, so nothing from the developer's
/// shell reaches it; coverage runs keep their profile output path.
fn profilarr() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_profilarr"));
    command
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|value| ("LLVM_PROFILE_FILE", value)));
    command
}

/// A server that answers one health check.
fn healthy_server() -> OneShot {
    OneShot::answer("200 OK", &[], &fixture("get_health").to_string())
}

/// The binary with `home` as the home directory, which holds no config file.
fn profilarr_in(home: &Path) -> Command {
    let mut command = profilarr();
    command.env("HOME", home).env("XDG_CONFIG_HOME", home);
    command
}

#[test]
fn a_reader_that_stops_early_is_a_success() {
    let mut child = profilarr()
        .args(["completions", "bash"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut first = [0_u8; 1];
    stdout.read_exact(&mut first).unwrap();
    drop(stdout);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stderr, [] as [u8; 0]);
}

#[test]
fn dynamic_completion_registration() {
    // With COMPLETE set and no completion arguments, the binary prints its
    // registration script.
    let output = profilarr().env("COMPLETE", "bash").output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("COMPLETE")
    );
}

#[test]
fn missing_default_config_file_means_defaults() {
    let server = healthy_server();
    let directory = tempfile::tempdir().unwrap();
    let output = profilarr_in(directory.path())
        .env("PROFILARR_BASE_URL", server.url())
        .arg("health")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("healthy")
    );
    assert!(server.request().starts_with("get /api/v1/health "));
}

/// A container image without a CA bundle still reaches an `http` server; the
/// proxy stands in for the host name's address.
#[test]
fn an_http_server_needs_no_system_root_certificates() {
    let server = healthy_server();
    let directory = tempfile::tempdir().unwrap();
    let output = profilarr_in(directory.path())
        .env("SSL_CERT_FILE", directory.path().join("missing.pem"))
        .env("SSL_CERT_DIR", directory.path().join("missing"))
        .env("HTTP_PROXY", server.url())
        .env("PROFILARR_BASE_URL", "http://profilarr:6868")
        .arg("health")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        server
            .request()
            .starts_with("get http://profilarr:6868/api/v1/health ")
    );
}
