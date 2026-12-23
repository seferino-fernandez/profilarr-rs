//! Command behaviour end to end, in process: help, local commands, request
//! bodies, error text and exit codes.

use profilarr_core::Method;
use profilarr_core::testing::{Canned, InMemory, RecordedBody, StatusCode};
use serde_json::{Value, json};

use crate::common::http::OneShot;
use crate::common::{env, fixture, isolated_env, run, run_env};

/// An upstream answering `method route` with `canned`.
fn answering(method: Method, route: &'static str, canned: Canned) -> InMemory {
    let upstream = InMemory::new();
    upstream.respond(method, route, canned);
    upstream
}

/// The JSON body of the one request `upstream` received, or `Null` when it
/// received another number of requests or a body that is not JSON.
fn only_json_body(upstream: &InMemory) -> Value {
    match upstream.requests().as_slice() {
        [request] => match &request.body {
            RecordedBody::Json(body) => body.clone(),
            RecordedBody::None | RecordedBody::Multipart { .. } => Value::Null,
        },
        _ => Value::Null,
    }
}

/// The stdout of `profilarr args... --help`, which must succeed.
fn help(args: &[&str]) -> String {
    let mut args = args.to_vec();
    args.push("--help");
    let ran = run_env(&args, &env());
    ran.assert_code(0);
    ran.out
}

#[test]
fn help_lists_subcommands() {
    let help = help(&[]);
    for group in [
        "health",
        "status",
        "system",
        "arr-instances",
        "settings",
        "databases",
        "jobs",
        "backups",
        "announcements",
    ] {
        assert!(help.contains(group), "{group}:\n{help}");
    }
}

#[test]
fn domain_help_lists_operator_commands() {
    for (domain, expected) in [
        ("system", &["health", "status", "openapi"][..]),
        ("arr-instances", &["list"]),
        (
            "databases",
            &["list", "get", "create", "update", "delete", "sync"],
        ),
        ("jobs", &["get", "wait"]),
        (
            "backups",
            &["list", "create", "download", "upload", "delete"],
        ),
        ("settings", &["get", "update"]),
        ("announcements", &["list", "get"]),
    ] {
        let help = help(&[domain]);
        for subcommand in expected {
            assert!(help.contains(subcommand), "{domain} {subcommand}:\n{help}");
        }
    }
}

#[test]
fn deletes_require_explicit_acknowledgement() {
    for args in [
        &["backups", "delete", "backup-test.tar.gz"][..],
        &["databases", "delete", "7"],
        &["settings", "update", "--retention-days", "7"],
    ] {
        let upstream = InMemory::new();
        let ran = run(args, &upstream);
        ran.assert_code(2);
        assert!(ran.err.contains("--yes"), "{args:?}: {}", ran.err);
        assert_eq!(upstream.requests(), [], "{args:?}");
    }
}

#[test]
fn backup_settings_help_lists_update_fields() {
    let help = help(&["settings", "update"]);
    for flag in ["--schedule", "--retention-days", "--enabled", "--yes"] {
        assert!(help.contains(flag), "{flag}:\n{help}");
    }
}

#[test]
fn backup_settings_update_with_yes_patches_settings() {
    let upstream = answering(
        Method::PATCH,
        "/api/v1/backups/settings",
        Canned::json(&fixture("update_backup_settings")),
    );
    let ran = run(
        &[
            "--output",
            "json",
            "settings",
            "update",
            "--retention-days",
            "7",
            "--yes",
        ],
        &upstream,
    );
    ran.assert_code(0);
    assert_eq!(
        ran.out,
        "{\n  \"operation\": \"update\",\n  \"count\": 1,\n  \"queued\": false\n}\n"
    );
    assert_eq!(only_json_body(&upstream), json!({"retentionDays": 7}));
}

#[test]
fn backup_polling_options_require_wait() {
    let ran = run_env(&["backups", "create", "--timeout", "30"], &env());
    ran.assert_code(2);
    assert!(ran.err.contains("--wait"), "{}", ran.err);
}

#[test]
fn completions_generate_static_scripts() {
    for (shell, expected) in [
        ("bash", "profilarr"),
        ("nushell", "export extern profilarr"),
    ] {
        let ran = run_env(&["completions", shell], &env());
        ran.assert_code(0);
        assert!(ran.out.contains(expected), "{shell}");
    }
}

#[test]
fn man_generates_pages() {
    let directory = tempfile::tempdir().unwrap();
    let out_dir = directory.path().join("man");
    run_env(&["man", out_dir.to_str().unwrap()], &env()).assert_code(0);
    assert!(out_dir.join("profilarr.1").exists());
}

#[test]
fn help_lists_verbosity_flags() {
    let help = help(&[]);
    assert!(help.contains("--verbose"), "{help}");
    assert!(help.contains("--quiet"), "{help}");
}

#[test]
fn verbosity_flag_parses() {
    run_env(&["-v", "completions", "bash"], &env()).assert_code(0);
}

#[test]
fn missing_api_key_errors_clearly() {
    let directory = tempfile::tempdir().unwrap();
    let ran = run_env(&["status"], &isolated_env(&directory));
    ran.assert_code(1);
    assert!(ran.err.contains("no API key configured"), "{}", ran.err);
}

#[test]
fn api_key_flag_wins_without_reading_env_api_key_file() {
    let server = OneShot::answer("200 OK", &[], "[]");
    let directory = tempfile::tempdir().unwrap();
    let env = isolated_env(&directory)
        .with("PROFILARR_BASE_URL", server.url())
        .with(
            "PROFILARR_API_KEY_FILE",
            directory.path().join("missing-key").display().to_string(),
        );
    let ran = run_env(
        &[
            "--api-key",
            "k",
            "--output",
            "json",
            "arr-instances",
            "list",
        ],
        &env,
    );
    ran.assert_code(0);
    let request = server.request();
    assert!(request.starts_with("get /api/v1/arr "), "{request}");
    assert!(request.contains("\r\nx-api-key: k\r\n"), "{request}");
}

#[test]
fn a_missing_config_file_fails_before_any_request() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("typo.toml");
    let missing_text = missing.display().to_string();
    let base = isolated_env(&directory)
        .with("PROFILARR_BASE_URL", "http://127.0.0.1:9")
        .with("PROFILARR_API_KEY", "test-key");
    for (args, env, expected) in [
        (
            vec!["--config", missing_text.as_str(), "arr-instances", "list"],
            base.clone(),
            format!("config file {missing_text} does not exist"),
        ),
        (
            vec!["arr-instances", "list"],
            base.with("PROFILARR_CONFIG", missing_text.as_str()),
            format!("config file {missing_text} set by PROFILARR_CONFIG does not exist"),
        ),
    ] {
        let ran = run_env(&args, &env);
        ran.assert_code(1);
        assert!(ran.err.contains(&expected), "{}", ran.err);
    }
}

#[test]
fn database_get_json_is_a_single_object() {
    let upstream = answering(
        Method::GET,
        "/api/v1/databases/{id}",
        Canned::json(&fixture("get_database")),
    );
    let ran = run(&["--output", "json", "databases", "get", "7"], &upstream);
    ran.assert_code(0);
    let value: Value = serde_json::from_str(&ran.out).unwrap();
    assert!(value.is_object(), "singular lookup returned {value}");
    assert_eq!(upstream.requests()[0].path, ["api", "v1", "databases", "7"]);
}

fn created() -> InMemory {
    answering(
        Method::POST,
        "/api/v1/databases",
        Canned::status(StatusCode::CREATED).with_json(&fixture("create_database")),
    )
}

#[test]
fn database_create_posts_operator_fields() {
    let upstream = created();
    run(
        &[
            "--output",
            "json",
            "databases",
            "create",
            "--name",
            "Private DB",
            "--repository-url",
            "https://example.test/private.git",
            "--branch",
            "main",
            "--pat",
            "secret-pat",
            "--git-user-name",
            "Profilarr Operator",
            "--git-user-email",
            "operator@example.test",
            "--sync-strategy",
            "60",
            "--auto-pull",
            "--local-ops-enabled",
            "--conflict-strategy",
            "align",
        ],
        &upstream,
    )
    .assert_code(0);
    assert_eq!(
        only_json_body(&upstream),
        json!({
            "name": "Private DB",
            "repository_url": "https://example.test/private.git",
            "branch": "main",
            "personal_access_token": "secret-pat",
            "git_user_name": "Profilarr Operator",
            "git_user_email": "operator@example.test",
            "sync_strategy": 60,
            "auto_pull": true,
            "local_ops_enabled": true,
            "conflict_strategy": "align"
        })
    );
}

const CREATE: [&str; 6] = [
    "databases",
    "create",
    "--name",
    "Dictionarry",
    "--repository-url",
    "https://github.com/Dictionarry-Hub/database",
];

#[test]
fn database_create_deserialization_warns_that_the_database_may_exist() {
    let upstream = answering(
        Method::POST,
        "/api/v1/databases",
        Canned::status(StatusCode::CREATED).with_body("not a database"),
    );
    let ran = run(&CREATE, &upstream);
    ran.assert_code(1);
    for expected in [
        "failed to decode response",
        "Profilarr may still have created the database",
        "`profilarr databases list`",
    ] {
        assert!(ran.err.contains(expected), "{expected}: {}", ran.err);
    }
    assert_eq!(upstream.requests().len(), 1);
}

#[test]
fn database_create_definite_error_omits_the_may_exist_hint() {
    let upstream = answering(
        Method::POST,
        "/api/v1/databases",
        Canned::status(StatusCode::BAD_REQUEST)
            .with_json(&json!({ "message": "repository URL is not reachable" })),
    );
    let ran = run(&CREATE, &upstream);
    ran.assert_code(1);
    assert!(
        ran.err.contains("repository URL is not reachable"),
        "{}",
        ran.err
    );
    assert!(!ran.err.contains("may still have created"), "{}", ran.err);
    assert_eq!(upstream.requests().len(), 1);
}

#[test]
fn database_create_with_pat_omits_unspecified_conflict_strategy() {
    let upstream = created();
    run(
        &[
            "databases",
            "create",
            "--name",
            "Private DB",
            "--repository-url",
            "https://example.test/private.git",
            "--pat",
            "test-pat",
            "--git-user-name",
            "Operator",
            "--git-user-email",
            "operator@example.test",
        ],
        &upstream,
    )
    .assert_code(0);
    assert_eq!(
        only_json_body(&upstream),
        json!({
            "name": "Private DB",
            "repository_url": "https://example.test/private.git",
            "personal_access_token": "test-pat",
            "git_user_name": "Operator",
            "git_user_email": "operator@example.test",
            "sync_strategy": 0,
            "auto_pull": false,
            "local_ops_enabled": false
        })
    );
}

#[test]
fn database_create_rejects_pat_with_explicit_strategy_without_local_ops() {
    let upstream = InMemory::new();
    let ran = run(
        &[
            "databases",
            "create",
            "--name",
            "Private DB",
            "--repository-url",
            "https://example.test/private.git",
            "--pat",
            "test-pat",
            "--git-user-name",
            "Operator",
            "--git-user-email",
            "operator@example.test",
            "--conflict-strategy",
            "override",
        ],
        &upstream,
    );
    assert_ne!(
        format!("{:?}", ran.code),
        format!("{:?}", std::process::ExitCode::SUCCESS)
    );
    assert!(ran.err.contains("conflict_strategy"), "{}", ran.err);
    assert!(
        ran.err.contains("requires local_ops_enabled"),
        "{}",
        ran.err
    );
    assert!(!ran.err.contains("test-pat"), "{}", ran.err);
    assert_eq!(upstream.requests(), []);
}

#[test]
fn database_sync_returns_queued_job_id_and_exits_4() {
    let upstream = answering(
        Method::POST,
        "/api/v1/databases/{id}/sync",
        Canned::status(StatusCode::ACCEPTED).with_json(&fixture("sync_database")),
    );
    let ran = run(&["--output", "json", "databases", "sync", "7"], &upstream);
    ran.assert_code(4);
    assert!(
        ran.out.contains("\"jobIds\": [\n    44\n  ]"),
        "{}",
        ran.out
    );
    assert_eq!(
        ran.err,
        "profilarr: job 44 is queued; follow it with `profilarr jobs wait 44`\n"
    );
}

#[test]
fn announcement_get_marks_read_endpoint_and_returns_detail() {
    let id = "01K8000000000000000000000B";
    let upstream = answering(
        Method::GET,
        "/api/v1/announcements/{id}",
        Canned::json(&fixture("get_announcement")),
    );
    let ran = run(&["--output", "json", "announcements", "get", id], &upstream);
    ran.assert_code(0);
    assert!(ran.out.contains("Use `/api/v1`."), "{}", ran.out);
    assert_eq!(
        upstream.requests()[0].path,
        ["api", "v1", "announcements", id]
    );
}

#[test]
fn jobs_wait_returns_an_immediately_completed_job() {
    let upstream = answering(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&fixture("get_job")),
    );
    let ran = run(&["--output", "json", "jobs", "wait", "44"], &upstream);
    ran.assert_code(0);
    assert!(
        ran.out.contains("\"queueStatus\": \"success\""),
        "{}",
        ran.out
    );
    assert_eq!(upstream.requests()[0].path, ["api", "v1", "jobs", "44"]);
}

#[test]
fn openapi_csv_lists_the_served_operations_and_json_is_the_document_pretty() {
    let document = fixture("get_open_api_spec");
    let upstream = answering(Method::GET, "/api/v1/openapi.json", Canned::json(&document));
    let csv = run(&["--output", "csv", "system", "openapi"], &upstream);
    csv.assert_code(0);
    assert_eq!(csv.out, "Method,Path,Summary\nGET,/api/v1/status,\n");
    let pretty = run(&["--output", "json", "system", "openapi"], &upstream);
    pretty.assert_code(0);
    assert_eq!(
        pretty.out,
        format!("{}\n", serde_json::to_string_pretty(&document).unwrap()),
        "json mode is pretty-printed like every other JSON output"
    );
}

#[test]
fn openapi_that_is_not_json_fails_without_quoting_the_body() {
    let upstream = answering(
        Method::GET,
        "/api/v1/openapi.json",
        Canned::status(StatusCode::OK).with_body("<html>sentinel</html>"),
    );
    for format in ["table", "json"] {
        let ran = run(&["--output", format, "system", "openapi"], &upstream);
        ran.assert_code(1);
        assert_eq!(ran.out, "");
        assert_eq!(
            ran.err,
            "profilarr: failed to decode response from /api/v1/openapi.json\n"
        );
    }
}

/// The JSON stdout of `profilarr --output json args...` over `upstream`.
#[expect(clippy::unwrap_used, reason = "the command prints JSON")]
fn json_stdout(args: &[&str], upstream: &InMemory) -> Value {
    let mut argv = vec!["--output", "json"];
    argv.extend(args);
    let ran = run(&argv, upstream);
    ran.assert_code(0);
    serde_json::from_str(&ran.out).unwrap()
}

#[test]
fn scheduled_job_json_separates_queue_state_from_latest_run() {
    let upstream = answering(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&fixture("get_job.queued_after_skipped_run")),
    );
    let value = json_stdout(&["jobs", "get", "7"], &upstream);
    assert_eq!(value["queueStatus"], "queued");
    assert_eq!(value["latestRun"]["status"], "skipped");
    assert!(value.get("status").is_none());
    assert!(value.get("result").is_none());
}

#[test]
fn status_json_labels_future_queue_entries_as_scheduled_jobs() {
    let upstream = answering(
        Method::GET,
        "/api/v1/status",
        Canned::json(&fixture("get_status")),
    );
    let value = json_stdout(&["status"], &upstream);
    assert_eq!(value["jobs"]["scheduled"], 15);
    assert!(value["jobs"].get("queued").is_none());
}

#[test]
fn arr_list_table_prints_unknown_arr_types() {
    let mut arr_instances = fixture("list_arr_instances");
    arr_instances[1]["type"] = json!("lidarr");
    let upstream = answering(Method::GET, "/api/v1/arr", Canned::json(&arr_instances));
    let ran = run(&["--output", "table", "arr-instances", "list"], &upstream);
    ran.assert_code(0);
    assert!(ran.out.contains("lidarr"), "{}", ran.out);
    assert!(ran.out.contains("Anime"), "{}", ran.out);
    assert_eq!(upstream.requests().len(), 1);
}

#[test]
fn arr_list_shows_the_detected_api_column() {
    let upstream = answering(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&fixture("list_arr_instances")),
    );
    let ran = run(&["--output", "table", "arr-instances", "list"], &upstream);
    ran.assert_code(0);
    let table = ran.out;
    let row_cells = |needle: &str| -> Vec<String> {
        let line = table
            .lines()
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("no table line contains {needle:?}:\n{table}"));
        line.split(['|', '\u{2502}'])
            .map(|cell| cell.trim().to_string())
            .collect()
    };
    let column = row_cells("Detected API")
        .iter()
        .position(|cell| cell == "Detected API")
        .unwrap();
    assert_eq!(row_cells("Series")[column], "v5", "{table}");
    assert_eq!(row_cells("Movies")[column], "", "{table}");

    let csv = run(&["--output", "csv", "arr-instances", "list"], &upstream);
    csv.assert_code(0);
    let headers: Vec<&str> = csv.out.lines().next().unwrap().split(',').collect();
    assert_eq!(headers[2..4], ["Type", "Detected API"], "{}", csv.out);
    assert_eq!(upstream.requests().len(), 2);
}

#[test]
fn scoped_key_403_reports_permission_denied() {
    let upstream = answering(
        Method::GET,
        "/api/v1/arr",
        Canned::status(StatusCode::FORBIDDEN)
            .with_json(&json!({"error": "API key does not have read access to Arr"})),
    );
    let ran = run(&["arr-instances", "list"], &upstream);
    ran.assert_code(1);
    assert_eq!(
        ran.err,
        "profilarr: permission denied (403): the API key does not have access to this \
         permission area: API key does not have read access to Arr\n",
    );
    assert_eq!(upstream.requests().len(), 1);
}

#[test]
fn expired_key_401_reports_expiry() {
    let upstream = answering(
        Method::GET,
        "/api/v1/status",
        Canned::status(StatusCode::UNAUTHORIZED)
            .with_json(&json!({"error": "API key has expired"})),
    );
    let ran = run(&["status"], &upstream);
    ran.assert_code(1);
    assert!(ran.err.contains("API key has expired"), "{}", ran.err);
    assert_eq!(upstream.requests().len(), 1);
}

#[test]
fn database_update_without_flags_uses_core_validation() {
    let upstream = InMemory::new();
    let ran = run(&["databases", "update", "7"], &upstream);
    assert_ne!(
        format!("{:?}", ran.code),
        format!("{:?}", std::process::ExitCode::SUCCESS)
    );
    assert!(
        ran.err.contains("at least one field must be provided"),
        "{}",
        ran.err
    );
    assert_eq!(upstream.requests(), []);
}

#[test]
fn database_update_accepts_every_core_conflict_strategy() {
    for strategy in <profilarr_core::models::ConflictStrategy as clap::ValueEnum>::value_variants()
    {
        let upstream = answering(
            Method::PATCH,
            "/api/v1/databases/{id}",
            Canned::json(&fixture("get_database")),
        );
        run(
            &[
                "databases",
                "update",
                "7",
                "--conflict-strategy",
                strategy.as_str(),
            ],
            &upstream,
        )
        .assert_code(0);
        assert_eq!(
            only_json_body(&upstream),
            json!({"conflict_strategy": strategy.as_str()})
        );
        assert_eq!(upstream.requests()[0].path, ["api", "v1", "databases", "7"]);
    }
}

#[test]
fn backup_settings_update_accepts_every_core_schedule() {
    for schedule in <profilarr_core::models::BackupSchedule as clap::ValueEnum>::value_variants() {
        let mut settings = fixture("update_backup_settings");
        settings["schedule"] = json!(schedule.as_str());
        let upstream = answering(
            Method::PATCH,
            "/api/v1/backups/settings",
            Canned::json(&settings),
        );
        run(
            &[
                "settings",
                "update",
                "--schedule",
                schedule.as_str(),
                "--yes",
            ],
            &upstream,
        )
        .assert_code(0);
        assert_eq!(
            only_json_body(&upstream),
            json!({"schedule": schedule.as_str()})
        );
    }
}

#[test]
fn value_enums_reject_unknown_spellings_listing_the_accepted_ones() {
    for (args, accepted) in [
        (
            &[
                "databases",
                "create",
                "--name",
                "n",
                "--repository-url",
                "u",
                "--conflict-strategy",
                "Override",
            ][..],
            "override, align, ask",
        ),
        (
            &["settings", "update", "--schedule", "never", "--yes"],
            "hourly, daily, weekly, monthly",
        ),
    ] {
        let upstream = InMemory::new();
        let ran = run(args, &upstream);
        ran.assert_code(2);
        assert!(ran.err.contains(accepted), "{}", ran.err);
        assert_eq!(upstream.requests(), []);
    }
}

#[test]
fn database_get_rejects_zero_id_as_a_usage_error() {
    let upstream = InMemory::new();
    let ran = run(&["databases", "get", "0"], &upstream);
    ran.assert_code(2);
    assert!(ran.err.contains("invalid value '0'"), "{}", ran.err);
    assert!(ran.err.contains("not a positive integer"), "{}", ran.err);
    assert_eq!(upstream.requests(), []);
}

#[test]
fn verbose_flags_send_core_request_logs_to_stderr() {
    let upstream = answering(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&fixture("list_arr_instances.empty")),
    );
    let quiet = run(&["--output", "json", "arr-instances", "list"], &upstream);
    quiet.assert_code(0);
    assert_eq!(quiet.err, "");

    let verbose = run(
        &["-vvv", "--output", "json", "arr-instances", "list"],
        &upstream,
    );
    verbose.assert_code(0);
    assert_eq!(verbose.out, "[]\n");
    assert!(verbose.err.contains("elapsed_ms"), "{}", verbose.err);
}
