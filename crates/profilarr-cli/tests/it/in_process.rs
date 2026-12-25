//! Drives the library entry points with in-memory streams and an in-memory
//! upstream, so no socket is opened and no child process is spawned.

use std::io;

use profilarr_cli::{Input, Output, Prebuilt, run_with_client};
use profilarr_core::Method;
use profilarr_core::env::MapEnv;
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use serde_json::{Value, json};

use crate::common::{Ran, argv, client, env, fixture, fixture_with, run, run_env, run_failing};

/// Runs `command` with `format` output over `upstream`.
fn run_as(format: &str, command: &[&str], upstream: &InMemory) -> Ran {
    let mut args = vec!["--output", format];
    args.extend(command);
    run(&args, upstream)
}

#[test]
fn unhealthy_health_writes_the_report_then_exits_3() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::json(&fixture("get_health.unhealthy")),
    );
    let ran = run_as("json", &["health"], &upstream);
    ran.assert_code(3);
    let report: Value = serde_json::from_str(&ran.out).unwrap();
    assert_eq!(report["status"], "unhealthy");
    assert_eq!(ran.err, "profilarr: Profilarr reports status unhealthy\n");
}

#[test]
fn an_upstream_error_reaches_stderr_with_nothing_on_stdout() {
    let ran = run_as("json", &["arr-instances", "list"], &InMemory::new());
    ran.assert_code(1);
    assert_eq!(ran.out, "");
    assert!(ran.err.starts_with("profilarr: "), "{}", ran.err);
}

#[test]
fn arguments_that_cannot_work_are_refused_before_config_loads() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing.toml");
    let env = MapEnv::new().with("PROFILARR_CONFIG", missing.display().to_string());
    for (command, reason) in [
        (["backups", "upload", "archive.zip"], ".tar.gz"),
        (["databases", "update", "7"], "at least one field"),
    ] {
        let ran = run_env(&command, &env);
        ran.assert_code(2);
        assert_eq!(ran.out, "");
        assert!(ran.err.contains(reason), "{}", ran.err);
        assert!(!ran.err.contains("missing.toml"), "{}", ran.err);
    }
}

#[test]
fn help_goes_uncoloured_to_stdout_with_exit_0() {
    let ran = run_env(&["--help"], &MapEnv::new());
    ran.assert_code(0);
    assert!(ran.out.contains("Usage: profilarr"), "{}", ran.out);
    assert!(!ran.out.contains('\u{1b}'), "{:?}", ran.out);
    assert_eq!(ran.err, "");
}

#[test]
fn usage_errors_go_uncoloured_to_stderr_with_exit_2() {
    let ran = run_env(&["no-such-command"], &MapEnv::new());
    ran.assert_code(2);
    assert_eq!(ran.out, "");
    assert!(ran.err.starts_with("error: "), "{}", ran.err);
    assert!(!ran.err.contains('\u{1b}'), "{:?}", ran.err);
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
        argv(args),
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

/// The stdout of `profilarr args...` over `upstream` in `env`, on a terminal 80
/// columns wide; the run must succeed.
fn on_terminal(args: &[&str], upstream: &InMemory, env: &MapEnv) -> String {
    let mut out = Terminal(Vec::new());
    let mut err = Vec::new();
    let code = run_with_client(
        argv(args),
        Prebuilt::new(client(upstream), env),
        &mut out,
        &mut err,
        &mut &b""[..],
    );
    let ran = Ran::new(code, out.0, err);
    ran.assert_code(0);
    ran.out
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
        let out = on_terminal(command, &upstream, &MapEnv::new());
        assert!(out.contains("red"), "{out:?}");
        assert!(out.contains("\u{1b}[1m"), "styled by the CLI: {out:?}");
        assert!(!out.contains("[31m"), "{out:?}");
        assert!(!out.contains("title"), "{out:?}");
    }
}

fn output_failure() -> io::Error {
    io::Error::new(io::ErrorKind::StorageFull, "injected output failure")
}

#[test]
fn a_stdout_that_cannot_be_written_exits_1_naming_the_cause() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&fixture("list_arr_instances")),
    );
    let ran = run_failing(&["arr-instances", "list"], &upstream, output_failure);
    ran.assert_code(1);
    assert_eq!(ran.err, "profilarr: injected output failure\n");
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
    for (format, expected) in [("csv", name), ("json", "\\u001b[31mred")] {
        let ran = run_as(format, &["databases", "list"], &upstream);
        ran.assert_code(0);
        assert!(ran.out.contains(expected), "{format}: {:?}", ran.out);
    }
}

#[test]
fn byte_slices_are_non_terminal_input() {
    let stdin: &[u8] = b"";
    assert!(!Input::is_terminal(&stdin));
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

/// A local backup to upload, and the directory that removes it when dropped.
#[expect(clippy::unwrap_used, reason = "test setup must write an archive")]
fn local_archive() -> (tempfile::TempDir, String) {
    let directory = tempfile::tempdir().unwrap();
    let archive = directory.path().join("backup-upload.tar.gz");
    std::fs::write(&archive, b"archive").unwrap();
    (directory, archive.display().to_string())
}

#[test]
fn every_write_prints_its_receipt_and_queued_writes_exit_4() {
    let (_directory, archive) = local_archive();
    for (command, receipt, code) in write_cases(&archive) {
        let ran = run_as("json", &command, &write_upstream());
        ran.assert_code(code);
        assert_eq!(
            serde_json::from_str::<Value>(&ran.out).unwrap(),
            receipt,
            "{command:?}"
        );
        if code == 4 {
            assert_eq!(
                ran.err,
                "profilarr: job 44 is queued; follow it with `profilarr jobs wait 44`\n"
            );
        } else {
            assert_eq!(ran.err, "", "{command:?}");
        }
    }
}

/// Runs `backups create --wait` over an upstream answering every poll of
/// job 44 with `poll`.
fn waited_backup(poll: Canned, timeout: &str) -> Ran {
    let upstream = InMemory::new();
    upstream.respond(
        Method::POST,
        "/api/v1/backups",
        Canned::json(&fixture("create_backup")),
    );
    upstream.respond(Method::GET, "/api/v1/jobs/{id}", poll);
    run_as(
        "json",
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
    let ran = waited_backup(
        Canned::status(StatusCode::BAD_GATEWAY).with_json(&json!({"message": "restarting"})),
        "5",
    );

    ran.assert_code(4);
    assert_eq!(
        serde_json::from_str::<Value>(&ran.out).unwrap(),
        queued_backup()
    );
    assert_eq!(
        ran.err,
        "profilarr: Profilarr rejected the request (HTTP 502): restarting\n  \
         job 44 may still be running; follow it with `profilarr jobs wait 44`\n"
    );
}

#[test]
fn a_wait_that_times_out_prints_the_queued_receipt_and_exits_4() {
    let ran = waited_backup(
        Canned::json(&fixture_with("get_job", "/status", json!("running"))),
        "1",
    );

    ran.assert_code(4);
    assert_eq!(
        serde_json::from_str::<Value>(&ran.out).unwrap(),
        queued_backup()
    );
    assert_eq!(
        ran.err,
        "profilarr: timed out waiting 1s for job 44\n  \
         job 44 may still be running; follow it with `profilarr jobs wait 44`\n"
    );
}

#[test]
fn a_wait_whose_job_did_not_succeed_exits_1_without_a_receipt() {
    for (job, message) in [
        ("get_job.failed", "job 44 failed: disk full"),
        ("get_job.cancelled", "job 44 was cancelled"),
    ] {
        let ran = waited_backup(Canned::json(&fixture(job)), "5");

        ran.assert_code(1);
        assert_eq!(ran.out, "", "{job}");
        assert_eq!(ran.err, format!("profilarr: {message}\n"));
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
        let ran = run_failing(command, &upstream, output_failure);

        ran.assert_code(expected);
        assert_eq!(
            ran.err,
            format!("profilarr: injected output failure\nprofilarr: {message}\n")
        );
    }
}

#[test]
fn a_write_without_a_usable_answer_says_how_to_check_before_retrying() {
    let (_directory, archive) = local_archive();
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
            &["backups", "upload", &archive],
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
            let ran = run_as("json", command, &upstream);

            ran.assert_code(1);
            let err = &ran.err;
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
    let ran = run_env(&["man", pages.to_str().unwrap()], &env());
    ran.assert_code(1);
    assert!(
        ran.err.starts_with(&format!(
            "profilarr: could not write man pages to {}: ",
            pages.display()
        )),
        "{}",
        ran.err
    );
}

#[test]
fn a_control_character_in_a_name_or_id_is_a_usage_error_before_any_request() {
    for command in [
        &["backups", "delete", "backup-a\t.tar.gz", "--yes"][..],
        &["announcements", "get", ".\t."],
        &["announcements", "get", "a\u{7f}"],
        &[
            "databases",
            "create",
            "--name",
            "Da\tta",
            "--repository-url",
            "https://example.test/db",
        ],
        &["databases", "update", "7", "--name", "Data\n"],
    ] {
        let upstream = InMemory::new();
        let ran = run_as("json", command, &upstream);

        ran.assert_code(2);
        assert_eq!(ran.out, "", "{command:?}");
        assert!(
            ran.err.contains("control characters"),
            "{command:?}: {}",
            ran.err
        );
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
            let ran = run_as("json", command, &upstream);

            ran.assert_code(2);
            assert_eq!(
                ran.err,
                "profilarr: invalid personal_access_token: must not be blank\n"
            );
            assert_eq!(upstream.requests(), [], "{command:?}");
        }
    }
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
        let ran = run_as(format, &["databases", "sync", "7"], &write_upstream());
        ran.assert_code(4);
        assert_eq!(ran.out, expected);
    }
}

#[test]
fn a_404_exits_1_with_one_line() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases/{id}",
        Canned::status(StatusCode::NOT_FOUND).with_json(&json!({"error": "Database not found"})),
    );
    let ran = run_as("json", &["databases", "get", "7"], &upstream);
    ran.assert_code(1);
    assert_eq!(ran.out, "");
    assert_eq!(
        ran.err,
        "profilarr: database 7 not found (404): Database not found\n"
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
    let ran = run_as(
        "json",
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
    ran.assert_code(1);
    assert_eq!(
        ran.err,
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
    let ran = run_as("csv", &["settings", "get"], &upstream);
    ran.assert_code(0);
    assert_eq!(
        ran.out,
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
    let ran = run_as("table", &["settings", "get"], &upstream);
    ran.assert_code(0);
    assert_eq!(
        ran.out,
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
    let piped = run(&["databases", "list"], &upstream);
    piped.assert_code(0);
    assert!(piped.out.contains(&long), "{}", piped.out);
    assert!(!piped.out.contains('…'), "{}", piped.out);

    let narrow = on_terminal(&["databases", "list"], &upstream, &env());
    assert!(narrow.contains('…'), "{narrow}");
    assert!(
        narrow.lines().all(|line| line.chars().count() <= 80),
        "{narrow}"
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
        let ran = run_as(format, args, &upstream);
        ran.assert_code(0);
        assert_eq!(ran.err, "", "{command}/{format}");
        assert_eq!(ran.out, expected, "{command}/{format}");
    }
}
