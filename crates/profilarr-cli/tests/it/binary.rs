//! The few behaviours that only the `profilarr` process itself has: how it
//! ends on a closed pipe, the completion hook that runs before the library,
//! and what it finds through the process environment, such as the default
//! config file and the system's root certificates.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
#[cfg(unix)]
use std::{
    ffi::OsStr,
    net::TcpListener,
    os::unix::ffi::OsStrExt as _,
    process::{Child, Output},
};

#[cfg(unix)]
use serde_json::{Value, json};

use crate::common::fixture;
use crate::common::http::OneShot;
#[cfg(unix)]
use crate::common::http::{respond, response};

/// The binary with a cleared environment, so nothing from the developer's
/// shell reaches it. Coverage runs keep their profile output path, and Windows
/// keeps the variable its sockets need.
fn profilarr() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_profilarr"));
    command.env_clear();
    for name in ["LLVM_PROFILE_FILE", "SystemRoot"] {
        command.envs(std::env::var_os(name).map(|value| (name, value)));
    }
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
fn a_shell_named_by_complete_gets_the_registration_script() {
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

/// A variable that is not UTF-8 is reported instead of being treated as
/// unset.
#[cfg(unix)]
#[test]
fn a_variable_that_is_not_utf_8_is_an_error() {
    let directory = tempfile::tempdir().unwrap();
    let output = profilarr_in(directory.path())
        .env("PROFILARR_API_KEY", OsStr::from_bytes(b"key-\xff"))
        .arg("status")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "profilarr: invalid PROFILARR_API_KEY: expected UTF-8 text\n"
    );
}

#[cfg(unix)]
#[test]
fn a_rust_log_that_is_not_utf_8_warns_and_is_ignored() {
    let server = healthy_server();
    let directory = tempfile::tempdir().unwrap();
    let output = profilarr_in(directory.path())
        .env("PROFILARR_BASE_URL", server.url())
        .env("RUST_LOG", OsStr::from_bytes(b"trace\xff"))
        .arg("health")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "profilarr: warning: RUST_LOG is not a valid log filter and is ignored\n"
    );
}

/// Sends `child` a Ctrl-C and returns how it ended.
#[cfg(unix)]
#[expect(clippy::unwrap_used, reason = "the test must be able to signal it")]
fn interrupt(child: Child) -> Output {
    let killed = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    child.wait_with_output().unwrap()
}

#[cfg(unix)]
#[test]
fn ctrl_c_during_a_wait_keeps_the_job_id() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let home = tempfile::tempdir().unwrap();
    let child = profilarr_in(home.path())
        .env(
            "PROFILARR_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        )
        .env("PROFILARR_API_KEY", "test-key")
        .args(["--output", "json", "backups", "create", "--wait"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (asked, waiting) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let queued = response("202 Accepted", &[], &fixture("create_backup").to_string());
        respond(&listener, queued.as_bytes()).unwrap();
        // The first status request never gets an answer.
        asked.send(respond(&listener, b"").unwrap()).unwrap();
    });
    let (head, _open) = waiting
        .recv_timeout(std::time::Duration::from_secs(20))
        .unwrap();
    assert!(head.starts_with("get /api/v1/jobs/44 "), "{head}");

    let output = interrupt(child);

    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"operation": "create", "jobIds": [44], "count": 1, "queued": true})
    );
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "profilarr: interrupted\n  \
         job 44 may still be running; follow it with `profilarr jobs wait 44`\n"
    );
}

#[cfg(unix)]
#[test]
fn ctrl_c_during_a_download_leaves_no_partial_file() {
    let server = OneShot::stall();
    let home = tempfile::tempdir().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let entries = || std::fs::read_dir(directory.path()).unwrap().count();
    let mut child = profilarr_in(home.path())
        .env("PROFILARR_BASE_URL", server.url())
        .env("PROFILARR_API_KEY", "test-key")
        .args(["backups", "download", "backup-test.tar.gz", "--dest"])
        .arg(directory.path().join("local.tar.gz"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while entries() == 0 {
        assert!(started.elapsed().as_secs() < 20, "no download started");
        assert_eq!(child.try_wait().unwrap(), None);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let output = interrupt(child);

    assert_eq!(entries(), 0, "{output:?}");
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!(
            "profilarr: interrupted; {} is unchanged\n",
            directory.path().join("local.tar.gz").display()
        )
    );
}
