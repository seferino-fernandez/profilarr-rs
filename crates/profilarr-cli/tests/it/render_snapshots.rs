//! Snapshots of every leaf command's stdout in table, csv and json, populated
//! and, for lists, empty; and of every leaf's `--help`.
//!
//! Insta trims trailing whitespace and normalises line endings, so each
//! capture must hold no carriage return and ends with an end-marker line that
//! keeps a changed final newline or trailing space visible.

use std::collections::BTreeSet;

use profilarr_cli::command;
use profilarr_core::Method;
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use serde_json::{Value, json};

use crate::common::{fixture, fixture_with, run, run_env};

/// A database name that needs CSV quoting and table wrapping.
const QUOTED_NAME: &str = "Data, \"quoted\"\nnext";

/// The end-of-capture marker.
const END: &str = "␄";

fn snapshot_text(name: &str, stdout: &str) -> String {
    assert!(!stdout.contains('\r'), "{name}: unexpected carriage return");
    format!("{stdout}{END}")
}

/// One command: its snapshot name, leaf path, arguments after the leaf, the
/// answers its upstream gives and the exit code it ends with.
struct Case {
    name: &'static str,
    leaf: [&'static str; 2],
    args: Vec<String>,
    answers: Vec<(Method, &'static str, Canned)>,
    code: u8,
    requests: usize,
}

impl Case {
    fn new(name: &'static str, leaf: [&'static str; 2], args: &[&str]) -> Self {
        Self {
            name,
            leaf,
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            answers: Vec::new(),
            code: 0,
            requests: 1,
        }
    }

    fn answer(mut self, method: Method, route: &'static str, body: &Value) -> Self {
        self.answers.push((method, route, Canned::json(body)));
        self
    }

    fn answer_canned(mut self, method: Method, route: &'static str, canned: Canned) -> Self {
        self.answers.push((method, route, canned));
        self
    }

    const fn queued(mut self) -> Self {
        self.code = 4;
        self
    }

    /// Marks a case that follows its job, so it sends a second request.
    const fn waits(mut self) -> Self {
        self.requests = 2;
        self
    }

    fn upstream(&self) -> InMemory {
        let upstream = InMemory::new();
        for (method, route, canned) in &self.answers {
            upstream.respond(method.clone(), route, canned.clone());
        }
        upstream
    }

    /// Runs the case in every format and snapshots stdout, with `scrub`
    /// removed from it.
    fn capture(&self, scrub: &str) {
        for format in ["table", "csv", "json"] {
            let mut args = vec!["--output", format, self.leaf[0], self.leaf[1]];
            args.extend(self.args.iter().map(String::as_str));
            let upstream = self.upstream();
            let ran = run(&args, &upstream);
            ran.assert_code(self.code);
            assert_eq!(upstream.requests().len(), self.requests, "{}", self.name);
            let note = if self.code == 4 {
                "profilarr: job 44 is queued; follow it with `profilarr jobs wait 44`\n"
            } else {
                ""
            };
            assert_eq!(ran.err, note, "{}/{format}", self.name);
            let stdout = if scrub.is_empty() {
                ran.out
            } else if format == "json" {
                // JSON escapes the backslashes of a Windows path.
                ran.out.replace(&scrub.replace('\\', r"\\"), "")
            } else {
                ran.out.replace(scrub, "")
            };
            insta::assert_snapshot!(
                format!("{}_{format}", self.name),
                snapshot_text(self.name, &stdout)
            );
        }
    }
}

fn system_cases() -> Vec<Case> {
    vec![
        Case::new("health", ["system", "health"], &[]).answer(
            Method::GET,
            "/api/v1/health",
            &fixture("get_health"),
        ),
        Case::new("status", ["system", "status"], &[]).answer(
            Method::GET,
            "/api/v1/status",
            &fixture("get_status"),
        ),
        Case::new("openapi", ["system", "openapi"], &[]).answer(
            Method::GET,
            "/api/v1/openapi.json",
            &fixture("get_open_api_spec"),
        ),
        Case::new("arr_list", ["arr-instances", "list"], &[]).answer(
            Method::GET,
            "/api/v1/arr",
            &fixture("list_arr_instances"),
        ),
    ]
}

fn database_cases() -> Vec<Case> {
    let named = |operation| fixture_with(operation, "/name", json!(QUOTED_NAME));
    vec![
        Case::new("database_list", ["databases", "list"], &[]).answer(
            Method::GET,
            "/api/v1/databases",
            &fixture_with("list_databases", "/0/name", json!(QUOTED_NAME)),
        ),
        Case::new("database_get", ["databases", "get"], &["7"]).answer(
            Method::GET,
            "/api/v1/databases/{id}",
            &named("get_database"),
        ),
        Case::new(
            "database_create",
            ["databases", "create"],
            &[
                "--name",
                "Data",
                "--repository-url",
                "https://example.test/db",
            ],
        )
        .answer(Method::POST, "/api/v1/databases", &named("create_database")),
        Case::new(
            "database_update",
            ["databases", "update"],
            &["7", "--name", "Data"],
        )
        .answer(
            Method::PATCH,
            "/api/v1/databases/{id}",
            &named("update_database"),
        ),
        Case::new("database_delete", ["databases", "delete"], &["7", "--yes"]).answer_canned(
            Method::DELETE,
            "/api/v1/databases/{id}",
            Canned::status(StatusCode::NO_CONTENT),
        ),
        Case::new("database_sync", ["databases", "sync"], &["7"])
            .answer(
                Method::POST,
                "/api/v1/databases/{id}/sync",
                &fixture("sync_database"),
            )
            .queued(),
        Case::new("database_wait", ["databases", "sync"], &["7", "--wait"])
            .answer(
                Method::POST,
                "/api/v1/databases/{id}/sync",
                &fixture("sync_database"),
            )
            .answer(Method::GET, "/api/v1/jobs/{id}", &fixture("get_job"))
            .waits(),
    ]
}

fn job_cases() -> Vec<Case> {
    vec![
        Case::new("job_get", ["jobs", "get"], &["44"]).answer(
            Method::GET,
            "/api/v1/jobs/{id}",
            &fixture("get_job"),
        ),
        Case::new("job_missing", ["jobs", "get"], &["45"]).answer(
            Method::GET,
            "/api/v1/jobs/{id}",
            &fixture("get_job.queued"),
        ),
        Case::new("job_wait", ["jobs", "wait"], &["44"]).answer(
            Method::GET,
            "/api/v1/jobs/{id}",
            &fixture("get_job"),
        ),
    ]
}

fn backup_cases(directory: &str) -> Vec<Case> {
    let dest = format!("{directory}/download.tar.gz");
    let upload = format!("{directory}/backup-upload.tar.gz");
    vec![
        Case::new("backup_list", ["backups", "list"], &[]).answer(
            Method::GET,
            "/api/v1/backups",
            &fixture("list_backups"),
        ),
        Case::new("backup_create", ["backups", "create"], &[])
            .answer(Method::POST, "/api/v1/backups", &fixture("create_backup"))
            .queued(),
        Case::new("backup_wait", ["backups", "create"], &["--wait"])
            .answer(Method::POST, "/api/v1/backups", &fixture("create_backup"))
            .answer(Method::GET, "/api/v1/jobs/{id}", &fixture("get_job"))
            .waits(),
        Case::new(
            "backup_download",
            ["backups", "download"],
            &["backup-test.tar.gz", "--dest", &dest, "--force"],
        )
        .answer_canned(
            Method::GET,
            "/api/v1/backups/{filename}",
            Canned::status(StatusCode::OK).with_body(&b"archive"[..]),
        ),
        Case::new("backup_upload", ["backups", "upload"], &[&upload]).answer(
            Method::POST,
            "/api/v1/backups/upload",
            &fixture("upload_backup"),
        ),
        Case::new(
            "backup_delete",
            ["backups", "delete"],
            &["backup-test.tar.gz", "--yes"],
        )
        .answer(
            Method::DELETE,
            "/api/v1/backups/{filename}",
            &fixture("delete_backup"),
        ),
        Case::new("backup_settings", ["settings", "get"], &[]).answer(
            Method::GET,
            "/api/v1/backups/settings",
            &fixture("get_backup_settings"),
        ),
        Case::new(
            "backup_update",
            ["settings", "update"],
            &["--retention-days", "7", "--yes"],
        )
        .answer(
            Method::PATCH,
            "/api/v1/backups/settings",
            &fixture("update_backup_settings"),
        ),
    ]
}

fn announcement_cases() -> Vec<Case> {
    vec![
        Case::new("announcement_list", ["announcements", "list"], &[]).answer(
            Method::GET,
            "/api/v1/announcements",
            &fixture("list_announcements"),
        ),
        Case::new("announcement_get", ["announcements", "get"], &["notice"]).answer(
            Method::GET,
            "/api/v1/announcements/{id}",
            &fixture("get_announcement"),
        ),
    ]
}

/// Every list command with an empty upstream answer.
fn empty_cases() -> Vec<Case> {
    [
        ("arr-instances", "/api/v1/arr", "list_arr_instances"),
        ("databases", "/api/v1/databases", "list_databases"),
        ("backups", "/api/v1/backups", "list_backups"),
        (
            "announcements",
            "/api/v1/announcements",
            "list_announcements",
        ),
    ]
    .into_iter()
    .map(|(group, route, operation)| {
        let name: &'static str = match group {
            "arr-instances" => "arr-instances_empty",
            "databases" => "databases_empty",
            "backups" => "backups_empty",
            _ => "announcements_empty",
        };
        Case::new(name, [group, "list"], &[]).answer(
            Method::GET,
            route,
            &fixture(&format!("{operation}.empty")),
        )
    })
    .collect()
}

/// Every `group leaf` path below a top-level group.
fn cli_leaves() -> BTreeSet<String> {
    command()
        .get_subcommands()
        .flat_map(|group| {
            group
                .get_subcommands()
                .map(|leaf| format!("{} {}", group.get_name(), leaf.get_name()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn every_leaf_has_a_populated_snapshot_and_every_list_an_empty_one() {
    let populated: BTreeSet<String> = [
        system_cases(),
        database_cases(),
        job_cases(),
        backup_cases("/tmp"),
        announcement_cases(),
    ]
    .into_iter()
    .flatten()
    .map(|case| case.leaf.join(" "))
    .collect();
    assert_eq!(populated, cli_leaves());
    let empty: BTreeSet<String> = empty_cases()
        .into_iter()
        .map(|case| case.leaf.join(" "))
        .collect();
    let lists: BTreeSet<String> = cli_leaves()
        .into_iter()
        .filter(|leaf| leaf.ends_with(" list"))
        .collect();
    assert_eq!(empty, lists);
}

#[test]
fn system_commands_render() {
    for case in system_cases() {
        case.capture("");
    }
}

#[test]
fn database_commands_render() {
    for case in database_cases() {
        case.capture("");
    }
}

#[test]
fn job_commands_render() {
    for case in job_cases() {
        case.capture("");
    }
}

#[test]
fn backup_and_settings_commands_render() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("backup-upload.tar.gz"), b"archive").unwrap();
    let path = directory.path().display().to_string();
    for case in backup_cases(&path) {
        case.capture(&format!("{path}/"));
    }
}

#[test]
fn announcement_commands_render() {
    for case in announcement_cases() {
        case.capture("");
    }
}

#[test]
fn empty_lists_render() {
    for case in empty_cases() {
        case.capture("");
    }
}

#[test]
fn every_leaf_help_renders() {
    for leaf in cli_leaves() {
        let mut args: Vec<&str> = leaf.split(' ').collect();
        args.push("--help");
        let ran = run_env(&args, &crate::common::env());
        ran.assert_code(0);
        assert_eq!(ran.err, "", "{leaf}");
        insta::assert_snapshot!(
            format!("help_{}", leaf.replace(' ', "_")),
            snapshot_text(&leaf, &ran.out)
        );
    }
}
