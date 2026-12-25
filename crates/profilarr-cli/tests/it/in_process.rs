//! Drives the library entry points with in-memory streams and an in-memory
//! upstream, so no socket is opened and no child process is spawned.

use std::io;
use std::process::ExitCode;

use profilarr_cli::{Input, Output, Prebuilt, run_with_client, run_with_env};
use profilarr_core::Method;
use profilarr_core::env::MapEnv;
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use serde_json::{Value, json};

use crate::common::{client, env, fixture, fixture_with};

fn argv(format: &str, command: &[&str]) -> Vec<String> {
    ["profilarr", "--output", format]
        .iter()
        .chain(command)
        .map(|arg| (*arg).to_owned())
        .collect()
}

fn assert_exit(actual: ExitCode, expected: ExitCode) {
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
}

#[test]
fn unhealthy_health_writes_the_report_then_exits_3() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::json(&fixture("get_health.unhealthy")),
    );
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_client(
        argv("json", &["health"]),
        Prebuilt::new(client(&upstream), &env()),
        &mut out,
        &mut err,
        &mut &b""[..],
    );
    assert_exit(code, ExitCode::from(3));
    let report: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(report["status"], "unhealthy");
    assert_eq!(err, b"profilarr: Profilarr reports status unhealthy\n");
}

#[test]
fn an_upstream_error_reaches_stderr_with_nothing_on_stdout() {
    let upstream = InMemory::new();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_client(
        argv("json", &["arr-instances", "list"]),
        Prebuilt::new(client(&upstream), &env()),
        &mut out,
        &mut err,
        &mut &b""[..],
    );
    assert_exit(code, ExitCode::FAILURE);
    assert_eq!(out, [] as [u8; 0], "{out:?}");
    assert!(err.starts_with(b"profilarr: "), "{err:?}");
}

/// Runs `argv` with `env` and empty stdin; returns the exit code, stdout and
/// stderr.
fn run_env(argv: &[&str], env: &MapEnv) -> (ExitCode, Vec<u8>, Vec<u8>) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_env(argv, env, &mut out, &mut err, &mut &b""[..]);
    (code, out, err)
}

#[test]
fn configuration_comes_from_the_given_environment_only() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing.toml");
    let env = MapEnv::new().with("PROFILARR_CONFIG", missing.display().to_string());
    let (code, out, err) = run_env(&["profilarr", "status"], &env);
    assert_exit(code, ExitCode::FAILURE);
    assert_eq!(out, [] as [u8; 0]);
    let err = String::from_utf8(err).unwrap();
    assert!(err.starts_with("profilarr: config file "), "{err}");
    assert!(err.contains("missing.toml"), "{err}");
}

#[test]
fn an_upload_name_is_checked_before_config_loads() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing.toml");
    let env = MapEnv::new().with("PROFILARR_CONFIG", missing.display().to_string());
    let (code, out, err) = run_env(&["profilarr", "backups", "upload", "archive.zip"], &env);
    assert_exit(code, ExitCode::from(2));
    assert_eq!(out, [] as [u8; 0]);
    let err = String::from_utf8(err).unwrap();
    assert!(err.contains(".tar.gz"), "{err}");
    assert!(!err.contains("missing.toml"), "{err}");
}

#[test]
fn help_goes_to_stdout_with_exit_0() {
    let (code, out, err) = run_env(&["profilarr", "--help"], &MapEnv::new());
    assert_exit(code, ExitCode::SUCCESS);
    assert!(String::from_utf8(out).unwrap().contains("Usage: profilarr"));
    assert_eq!(err, [] as [u8; 0]);
}

#[test]
fn usage_errors_go_uncoloured_to_stderr_with_exit_2() {
    let (code, out, err) = run_env(&["profilarr", "no-such-command"], &MapEnv::new());
    assert_exit(code, ExitCode::from(2));
    assert_eq!(out, [] as [u8; 0]);
    let err = String::from_utf8(err).unwrap();
    assert!(err.starts_with("error: "), "{err}");
    assert!(!err.contains('\u{1b}'), "{err:?}");
}

/// An output that claims to be a terminal, so table rendering may use the
/// terminal width and clap may colour its messages.
struct Terminal(Vec<u8>);

impl io::Write for Terminal {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Output for Terminal {
    fn is_terminal(&self) -> bool {
        true
    }
    fn terminal_width(&self) -> Option<u16> {
        Some(80)
    }
}

/// Runs `profilarr` with `args` in `env` on two terminals, over an upstream
/// that is healthy; returns whether stdout and stderr were coloured.
fn coloured(args: &[&str], env: &MapEnv) -> (bool, bool) {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::json(&fixture("get_health")),
    );
    let mut out = Terminal(Vec::new());
    let mut err = Terminal(Vec::new());
    let _code = run_with_client(
        std::iter::once("profilarr").chain(args.iter().copied()),
        Prebuilt::new(client(&upstream), env),
        &mut out,
        &mut err,
        &mut &b""[..],
    );
    (out.0.contains(&0x1b), err.0.contains(&0x1b))
}

#[test]
fn help_errors_tables_and_logs_follow_the_same_colour_rules() {
    let dumb = MapEnv::new().with("TERM", "dumb");
    for (env, expected) in [
        (MapEnv::new(), true),
        (MapEnv::new().with("TERM", "xterm-256color"), true),
        (MapEnv::new().with("NO_COLOR", "1"), false),
        (MapEnv::new().with("CLICOLOR", "0"), false),
        (dumb.clone(), false),
        (dumb.with("CLICOLOR_FORCE", "1"), true),
    ] {
        assert_eq!(coloured(&["--help"], &env), (expected, false), "{env:?}");
        assert_eq!(
            coloured(&["no-such-command"], &env),
            (false, expected),
            "{env:?}"
        );
        assert_eq!(
            coloured(&["-vvv", "health"], &env),
            (expected, expected),
            "{env:?}"
        );
    }
}

#[test]
fn escape_sequences_in_the_data_never_reach_a_terminal_table_or_card() {
    let name = "\u{1b}[31mred\u{1b}]0;title\u{7}";
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases",
        Canned::json(&fixture_with("list_databases", "/0/name", json!(name))),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/databases/{id}",
        Canned::json(&fixture_with("get_database", "/name", json!(name))),
    );
    for command in [&["databases", "list"][..], &["databases", "get", "7"]] {
        let mut out = Terminal(Vec::new());
        let code = run_with_client(
            argv("table", command),
            Prebuilt::new(client(&upstream), &MapEnv::new()),
            &mut out,
            &mut Vec::new(),
            &mut &b""[..],
        );
        assert_exit(code, ExitCode::SUCCESS);
        let out = String::from_utf8(out.0).unwrap();
        assert!(out.contains("red"), "{out:?}");
        assert!(out.contains("\u{1b}[1m"), "styled by the CLI: {out:?}");
        assert!(!out.contains("[31m"), "{out:?}");
        assert!(!out.contains("title"), "{out:?}");
    }
}

struct FailingOutput(io::ErrorKind);

impl io::Write for FailingOutput {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(self.0, "injected output failure"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(self.0, "injected output failure"))
    }
}

impl Output for FailingOutput {}

#[test]
fn a_broken_pipe_succeeds_and_other_write_errors_fail() {
    for (kind, expected, message) in [
        (io::ErrorKind::BrokenPipe, ExitCode::SUCCESS, &b""[..]),
        (
            io::ErrorKind::Other,
            ExitCode::FAILURE,
            &b"profilarr: injected output failure\n"[..],
        ),
    ] {
        let upstream = InMemory::new();
        upstream.respond(
            Method::GET,
            "/api/v1/arr",
            Canned::json(&fixture("list_arr_instances")),
        );
        let mut err = Vec::new();
        let code = run_with_client(
            argv("csv", &["arr-instances", "list"]),
            Prebuilt::new(client(&upstream), &env()),
            &mut FailingOutput(kind),
            &mut err,
            &mut &b""[..],
        );
        assert_exit(code, expected);
        assert_eq!(err, message);
    }
}

#[test]
fn a_plain_output_reports_no_terminal_width() {
    assert_eq!(Output::terminal_width(&Vec::new()), None);
}

#[test]
fn csv_and_json_carry_escape_bytes_from_the_data_unchanged() {
    let name = "\u{1b}[31mred";
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases",
        Canned::json(&fixture_with("list_databases", "/0/name", json!(name))),
    );
    let mut csv = Vec::new();
    assert_exit(
        run_with_client(
            argv("csv", &["databases", "list"]),
            Prebuilt::new(client(&upstream), &env()),
            &mut csv,
            &mut Vec::new(),
            &mut &b""[..],
        ),
        ExitCode::SUCCESS,
    );
    assert!(String::from_utf8(csv).unwrap().contains(name));
    let (_, out, _) = run_json(&["databases", "list"], &upstream);
    assert!(String::from_utf8(out).unwrap().contains("\\u001b[31mred"));
}

/// Stdin is a plain byte slice; reading it here keeps the trait honest.
#[test]
fn byte_slices_are_non_terminal_input() {
    let stdin: &[u8] = b"";
    assert!(!Input::is_terminal(&stdin));
}

/// Runs `command` with JSON output over `upstream`; returns the exit code,
/// stdout and stderr.
fn run_json(command: &[&str], upstream: &InMemory) -> (ExitCode, Vec<u8>, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_client(
        argv("json", command),
        Prebuilt::new(client(upstream), &env()),
        &mut out,
        &mut err,
        &mut &b""[..],
    );
    (code, out, String::from_utf8_lossy(&err).into_owned())
}

/// An upstream that answers every write command and the job they enqueue.
fn write_upstream() -> InMemory {
    let upstream = InMemory::new();
    for (method, route, body) in [
        (
            Method::POST,
            "/api/v1/databases",
            fixture("create_database"),
        ),
        (
            Method::PATCH,
            "/api/v1/databases/{id}",
            fixture("update_database"),
        ),
        (
            Method::POST,
            "/api/v1/databases/{id}/sync",
            fixture("sync_database"),
        ),
        (Method::POST, "/api/v1/backups", fixture("create_backup")),
        (
            Method::POST,
            "/api/v1/backups/upload",
            fixture("upload_backup"),
        ),
        (
            Method::DELETE,
            "/api/v1/backups/{filename}",
            fixture("delete_backup"),
        ),
        (
            Method::PATCH,
            "/api/v1/backups/settings",
            fixture("update_backup_settings"),
        ),
        (Method::GET, "/api/v1/jobs/{id}", fixture("get_job")),
    ] {
        upstream.respond(method, route, Canned::json(&body));
    }
    upstream.respond(
        Method::DELETE,
        "/api/v1/databases/{id}",
        Canned::status(StatusCode::NO_CONTENT),
    );
    upstream
}

/// Each write command, the receipt it prints and its exit code; `archive`
/// is a local backup to upload.
fn write_cases(archive: &str) -> [(Vec<&str>, Value, u8); 10] {
    [
        (
            vec![
                "databases",
                "create",
                "--name",
                "Data",
                "--repository-url",
                "https://example.test/db",
            ],
            json!({"operation": "create", "databaseIds": [7], "count": 1, "queued": false}),
            0,
        ),
        (
            vec!["databases", "update", "7", "--name", "Data"],
            json!({"operation": "update", "databaseIds": [7], "count": 1, "queued": false}),
            0,
        ),
        (
            vec!["databases", "delete", "3", "--yes"],
            json!({"operation": "delete", "databaseIds": [3], "count": 1, "queued": false}),
            0,
        ),
        (
            vec!["databases", "sync", "7"],
            json!({"operation": "sync", "jobIds": [44], "count": 1, "queued": true}),
            4,
        ),
        (
            vec!["databases", "sync", "7", "--wait"],
            json!({"operation": "sync", "jobIds": [44], "count": 1, "queued": false}),
            0,
        ),
        (
            vec!["backups", "create"],
            json!({"operation": "create", "jobIds": [44], "count": 1, "queued": true}),
            4,
        ),
        (
            vec!["backups", "create", "--wait"],
            json!({"operation": "create", "jobIds": [44], "count": 1, "queued": false}),
            0,
        ),
        (
            vec!["backups", "upload", archive],
            json!({"operation": "upload", "backupIds": ["backup-stored.tar.gz"], "count": 1, "queued": false}),
            0,
        ),
        (
            vec!["backups", "delete", "backup-test.tar.gz", "--yes"],
            json!({"operation": "delete", "backupIds": ["backup-test.tar.gz"], "count": 1, "queued": false}),
            0,
        ),
        (
            vec!["settings", "update", "--retention-days", "7", "--yes"],
            json!({"operation": "update", "count": 1, "queued": false}),
            0,
        ),
    ]
}

#[test]
fn every_write_prints_its_receipt_and_queued_writes_exit_4() {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("backup-upload.tar.gz");
    std::fs::write(&archive, b"archive").unwrap();
    for (command, receipt, code) in write_cases(archive.to_str().unwrap()) {
        let (actual, out, err) = run_json(&command, &write_upstream());
        assert_exit(actual, ExitCode::from(code));
        assert_eq!(
            serde_json::from_slice::<Value>(&out).unwrap(),
            receipt,
            "{command:?}"
        );
        if code == 4 {
            assert_eq!(
                err,
                "profilarr: job 44 is queued; follow it with `profilarr jobs wait 44`\n"
            );
        } else {
            assert_eq!(err, "", "{command:?}");
        }
    }
}

/// Runs `backups create --wait` over an upstream answering every poll of
/// job 44 with `poll`.
fn waited_backup(poll: Canned, timeout: &str) -> (ExitCode, Vec<u8>, String) {
    let upstream = InMemory::new();
    upstream.respond(
        Method::POST,
        "/api/v1/backups",
        Canned::json(&fixture("create_backup")),
    );
    upstream.respond(Method::GET, "/api/v1/jobs/{id}", poll);
    run_json(
        &["backups", "create", "--wait", "--timeout", timeout],
        &upstream,
    )
}

/// The receipt of a queued backup whose job is 44.
fn queued_backup() -> Value {
    json!({"operation": "create", "jobIds": [44], "count": 1, "queued": true})
}

#[test]
fn a_wait_that_cannot_read_the_job_prints_the_queued_receipt_and_exits_4() {
    let (code, out, err) = waited_backup(
        Canned::status(StatusCode::BAD_GATEWAY).with_json(&json!({"message": "restarting"})),
        "5",
    );

    assert_exit(code, ExitCode::from(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&out).unwrap(),
        queued_backup()
    );
    assert_eq!(
        err,
        "profilarr: Profilarr rejected the request (HTTP 502): restarting\n  \
         job 44 may still be running; follow it with `profilarr jobs wait 44`\n"
    );
}

#[test]
fn a_wait_that_times_out_prints_the_queued_receipt_and_exits_4() {
    let (code, out, err) = waited_backup(
        Canned::json(&fixture_with("get_job", "/status", json!("running"))),
        "1",
    );

    assert_exit(code, ExitCode::from(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&out).unwrap(),
        queued_backup()
    );
    assert_eq!(
        err,
        "profilarr: timed out waiting 1s for job 44\n  \
         job 44 may still be running; follow it with `profilarr jobs wait 44`\n"
    );
}

#[test]
fn a_wait_whose_job_did_not_succeed_exits_1_without_a_receipt() {
    for (status, message) in [
        ("failed", "job 44 failed: "),
        ("cancelled", "job 44 was cancelled"),
    ] {
        let (code, out, err) = waited_backup(
            Canned::json(&fixture_with("get_job", "/status", json!(status))),
            "5",
        );

        assert_exit(code, ExitCode::FAILURE);
        assert_eq!(out, [] as [u8; 0], "{status}");
        assert!(err.starts_with(&format!("profilarr: {message}")), "{err}");
    }
}

#[test]
fn an_unwritable_stdout_keeps_the_job_id_and_the_exit_code_of_the_run() {
    for (command, expected, message) in [
        (
            &["backups", "create"][..],
            4,
            "job 44 is queued; follow it with `profilarr jobs wait 44`",
        ),
        (&["health"], 3, "Profilarr reports status unhealthy"),
    ] {
        let upstream = write_upstream();
        upstream.respond(
            Method::GET,
            "/api/v1/health",
            Canned::json(&fixture("get_health.unhealthy")),
        );
        let mut err = Vec::new();
        let code = run_with_client(
            argv("json", command),
            Prebuilt::new(client(&upstream), &env()),
            &mut FailingOutput(io::ErrorKind::StorageFull),
            &mut err,
            &mut &b""[..],
        );

        assert_exit(code, ExitCode::from(expected));
        assert_eq!(
            String::from_utf8(err).unwrap(),
            format!("profilarr: injected output failure\nprofilarr: {message}\n")
        );
    }
}

#[test]
fn a_write_without_a_usable_answer_says_how_to_check_before_retrying() {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("backup-upload.tar.gz");
    std::fs::write(&archive, b"archive").unwrap();
    for (method, route, command, check) in [
        (
            Method::POST,
            "/api/v1/databases",
            &[
                "databases",
                "create",
                "--name",
                "Data",
                "--repository-url",
                "https://example.test/db",
            ][..],
            "`profilarr databases list`",
        ),
        (
            Method::POST,
            "/api/v1/databases/{id}/sync",
            &["databases", "sync", "7"],
            "`profilarr status`",
        ),
        (
            Method::POST,
            "/api/v1/backups",
            &["backups", "create"],
            "`profilarr status`",
        ),
        (
            Method::POST,
            "/api/v1/backups/upload",
            &["backups", "upload", archive.to_str().unwrap()],
            "`profilarr backups list`",
        ),
    ] {
        for (status, unknown) in [
            (StatusCode::BAD_GATEWAY, true),
            (StatusCode::GATEWAY_TIMEOUT, true),
            (StatusCode::INTERNAL_SERVER_ERROR, false),
        ] {
            let upstream = InMemory::new();
            upstream.respond(method.clone(), route, Canned::status(status));
            let (code, _, err) = run_json(command, &upstream);

            assert_exit(code, ExitCode::FAILURE);
            assert_eq!(err.contains(check), unknown, "{command:?} {status}: {err}");
            assert_eq!(err.contains("before retrying"), unknown, "{err}");
        }
    }
}

#[test]
fn man_pages_that_cannot_be_written_name_the_directory() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("file");
    std::fs::write(&file, b"").unwrap();
    let pages = file.join("man1");
    let (code, _, err) = run_env(
        &["profilarr", "man", pages.to_str().unwrap()],
        &MapEnv::new(),
    );
    assert_exit(code, ExitCode::FAILURE);
    let err = String::from_utf8(err).unwrap();
    assert!(
        err.starts_with(&format!(
            "profilarr: could not write man pages to {}: ",
            pages.display()
        )),
        "{err}"
    );
}

#[test]
fn a_control_character_in_a_name_or_id_is_a_usage_error_before_any_request() {
    for command in [
        &["backups", "delete", "backup-a\t.tar.gz", "--yes"][..],
        &["announcements", "get", ".\t."],
        &["announcements", "get", "a\u{7f}"],
    ] {
        let upstream = InMemory::new();
        let (code, out, err) = run_json(command, &upstream);

        assert_exit(code, ExitCode::from(2));
        assert_eq!(out, [] as [u8; 0], "{command:?}");
        assert!(err.contains("control characters"), "{command:?}: {err}");
        assert_eq!(upstream.requests(), [], "{command:?}");
    }
}

#[test]
fn a_blank_token_is_a_usage_error_before_any_request() {
    for blank in ["", " \t"] {
        for command in [
            &[
                "databases",
                "create",
                "--name",
                "Data",
                "--repository-url",
                "https://example.test/db",
                "--pat",
                blank,
            ][..],
            &["databases", "update", "7", "--pat", blank],
        ] {
            let upstream = write_upstream();
            let (code, _, err) = run_json(command, &upstream);

            assert_exit(code, ExitCode::from(2));
            assert_eq!(
                err,
                "profilarr: invalid personal_access_token: must not be blank\n"
            );
            assert_eq!(upstream.requests(), [], "{command:?}");
        }
    }
}

#[test]
fn the_receipt_keeps_its_key_order() {
    let (_, out, _) = run_json(&["databases", "delete", "3", "--yes"], &write_upstream());
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "{\n  \"operation\": \"delete\",\n  \"databaseIds\": [\n    3\n  ],\n  \"count\": 1,\n  \"queued\": false\n}\n"
    );
}

#[test]
fn a_receipt_is_one_row_in_table_and_csv() {
    for (format, expected) in [
        ("csv", "Operation,Job IDs,Count,Queued\nsync,44,1,true\n"),
        (
            "table",
            concat!(
                "+-----------+---------+-------+--------+\n",
                "| Operation | Job IDs | Count | Queued |\n",
                "+======================================+\n",
                "| sync      | 44      | 1     | Yes    |\n",
                "+-----------+---------+-------+--------+\n",
            ),
        ),
    ] {
        let mut out = Vec::new();
        let code = run_with_client(
            argv(format, &["databases", "sync", "7"]),
            Prebuilt::new(client(&write_upstream()), &env()),
            &mut out,
            &mut Vec::new(),
            &mut &b""[..],
        );
        assert_exit(code, ExitCode::from(4));
        assert_eq!(String::from_utf8(out).unwrap(), expected);
    }
}

#[test]
fn a_404_exits_1_with_one_line() {
    let (code, out, err) = run_json(&["databases", "get", "7"], &InMemory::new());
    assert_exit(code, ExitCode::FAILURE);
    assert_eq!(out, [] as [u8; 0]);
    assert_eq!(
        err,
        "profilarr: database 7 not found (404): no canned response for GET /api/v1/databases/{id}\n"
    );
}

#[test]
fn an_api_error_adds_the_upstream_message_once() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::POST,
        "/api/v1/databases",
        Canned::status(StatusCode::BAD_REQUEST)
            .with_json(&json!({"message": "repository URL is not reachable"})),
    );
    let (code, _, err) = run_json(
        &[
            "databases",
            "create",
            "--name",
            "Data",
            "--repository-url",
            "https://example.test/db",
        ],
        &upstream,
    );
    assert_exit(code, ExitCode::FAILURE);
    assert_eq!(
        err,
        "profilarr: Profilarr rejected the request (HTTP 400): repository URL is not reachable\n"
    );
}

#[test]
fn detail_commands_render_csv_as_one_row() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/backups/settings",
        Canned::json(&fixture("get_backup_settings")),
    );
    let mut out = Vec::new();
    let code = run_with_client(
        argv("csv", &["settings", "get"]),
        Prebuilt::new(client(&upstream), &env()),
        &mut out,
        &mut Vec::new(),
        &mut &b""[..],
    );
    assert_exit(code, ExitCode::SUCCESS);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "Schedule,Retention Days,Enabled,Database,Compression\ndaily,7,true,false,true\n"
    );
}

#[test]
fn detail_tables_are_cards_with_yes_and_no() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/backups/settings",
        Canned::json(&fixture("get_backup_settings")),
    );
    let mut out = Vec::new();
    let code = run_with_client(
        argv("table", &["settings", "get"]),
        Prebuilt::new(client(&upstream), &env()),
        &mut out,
        &mut Vec::new(),
        &mut &b""[..],
    );
    assert_exit(code, ExitCode::SUCCESS);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        concat!(
            "Schedule        daily\n",
            "Retention Days  7\n",
            "Enabled         Yes\n",
            "Database        No\n",
            "Compression     Yes\n",
        )
    );
}

#[test]
fn a_long_cell_is_truncated_on_a_narrow_terminal_and_whole_when_piped() {
    let long = "x".repeat(300);
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases",
        Canned::json(&fixture_with(
            "list_databases",
            "/0/repository_url",
            json!(long),
        )),
    );
    let mut piped = Vec::new();
    assert_exit(
        run_with_client(
            argv("table", &["databases", "list"]),
            Prebuilt::new(client(&upstream), &env()),
            &mut piped,
            &mut Vec::new(),
            &mut &b""[..],
        ),
        ExitCode::SUCCESS,
    );
    let piped = String::from_utf8(piped).unwrap();
    assert!(piped.contains(&long), "{piped}");
    assert!(!piped.contains('…'), "{piped}");

    let mut terminal = Terminal(Vec::new());
    assert_exit(
        run_with_client(
            argv("table", &["databases", "list"]),
            Prebuilt::new(client(&upstream), &env()),
            &mut terminal,
            &mut Vec::new(),
            &mut &b""[..],
        ),
        ExitCode::SUCCESS,
    );
    let narrow = String::from_utf8(anstream::adapter::strip_bytes(&terminal.0).into_vec()).unwrap();
    assert!(narrow.contains('…'), "{narrow}");
    assert!(
        narrow.lines().all(|line| line.chars().count() <= 80),
        "{narrow}"
    );
}

#[test]
fn openapi_json_is_pretty_and_tables_summarise_operations() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/openapi.json",
        Canned::json(&fixture("get_open_api_spec")),
    );
    let (code, out, _) = run_json(&["system", "openapi"], &upstream);
    assert_exit(code, ExitCode::SUCCESS);
    let text = String::from_utf8(out).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        fixture("get_open_api_spec")
    );
    assert!(text.starts_with("{\n  \""), "{text}");
    let mut csv = Vec::new();
    assert_exit(
        run_with_client(
            argv("csv", &["system", "openapi"]),
            Prebuilt::new(client(&upstream), &env()),
            &mut csv,
            &mut Vec::new(),
            &mut &b""[..],
        ),
        ExitCode::SUCCESS,
    );
    assert_eq!(
        String::from_utf8(csv).unwrap(),
        "Method,Path,Summary\nGET,/api/v1/status,\n"
    );
}

/// An announcement title whose carriage return CSV must quote.
const CARRIAGE_RETURN_TITLE: &str = "News\rUpdate";

#[test]
fn a_carriage_return_is_quoted_in_csv_and_kept_in_tables_and_json() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/announcements",
        Canned::json(&fixture_with(
            "list_announcements",
            "/0/title",
            json!(CARRIAGE_RETURN_TITLE),
        )),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/announcements/{id}",
        Canned::json(&fixture_with(
            "get_announcement",
            "/title",
            json!(CARRIAGE_RETURN_TITLE),
        )),
    );
    for (command, format, expected) in [
        (
            "get",
            "csv",
            "ID,Severity,Title,Published,Read At,Body\n01K8000000000000000000000B,warning,\"News\rUpdate\",2026-07-21T12:00:00Z,2026-07-22T12:00:00Z,Use `/api/v1`.\n",
        ),
        (
            "get",
            "json",
            "{\n  \"id\": \"01K8000000000000000000000B\",\n  \"title\": \"News\\rUpdate\",\n  \"severity\": \"warning\",\n  \"publishedAt\": \"2026-07-21T12:00:00Z\",\n  \"readAt\": \"2026-07-22T12:00:00Z\",\n  \"body\": \"Use `/api/v1`.\"\n}\n",
        ),
        (
            "get",
            "table",
            "ID         01K8000000000000000000000B\nSeverity   warning\nTitle      News\rUpdate\nPublished  2026-07-21T12:00:00Z\nRead At    2026-07-22T12:00:00Z\nBody       Use `/api/v1`.\n",
        ),
        (
            "list",
            "csv",
            "ID,Severity,Title,Published,Read At\n01K8000000000000000000000B,warning,\"News\rUpdate\",2026-07-21T12:00:00Z,\n",
        ),
        (
            "list",
            "json",
            "[\n  {\n    \"id\": \"01K8000000000000000000000B\",\n    \"title\": \"News\\rUpdate\",\n    \"severity\": \"warning\",\n    \"publishedAt\": \"2026-07-21T12:00:00Z\"\n  }\n]\n",
        ),
        (
            "list",
            "table",
            concat!(
                "+----------------------------+----------+-------------+----------------------+---------+\n",
                "| ID                         | Severity | Title       | Published            | Read At |\n",
                "+======================================================================================+\n",
                "| 01K8000000000000000000000B | warning  | News\rUpdate | 2026-07-21T12:00:00Z |         |\n",
                "+----------------------------+----------+-------------+----------------------+---------+\n",
            ),
        ),
    ] {
        let args: &[&str] = if command == "get" {
            &["announcements", "get", "notice"]
        } else {
            &["announcements", "list"]
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_with_client(
            argv(format, args),
            Prebuilt::new(client(&upstream), &env()),
            &mut out,
            &mut err,
            &mut &b""[..],
        );
        assert_exit(code, ExitCode::SUCCESS);
        assert_eq!(err, [] as [u8; 0], "{command}/{format}");
        assert_eq!(
            String::from_utf8(out).unwrap(),
            expected,
            "{command}/{format}"
        );
    }
}

#[test]
fn piped_help_and_usage_errors_are_not_coloured() {
    let (code, out, _) = run_env(&["profilarr", "--help"], &MapEnv::new());
    assert_exit(code, ExitCode::SUCCESS);
    assert!(out.starts_with(b"Profilarr from the terminal"));
    assert!(!out.contains(&0x1b));

    let (usage, _, err) = run_env(&["profilarr", "no-such-command"], &MapEnv::new());
    assert_exit(usage, ExitCode::from(2));
    assert!(err.starts_with(b"error: "));
    assert!(!err.contains(&0x1b));
}
