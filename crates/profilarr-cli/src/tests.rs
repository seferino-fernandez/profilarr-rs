//! Checks properties of the whole command tree and of the run entry point.

use std::cell::Cell;
use std::process::ExitCode;

use clap::CommandFactory;
use profilarr_core::env::MapEnv;
use profilarr_core::testing::{Canned, InMemory};
use profilarr_core::{Method, ProfilarrClient, SecretString};

use crate::app::{Connect, Session, run_inner};
use crate::cli::Cli;

/// Supplies required arguments and visits every runnable path in Clap's tree.
fn command_cases(command: &clap::Command, mut args: Vec<String>, cases: &mut Vec<Vec<String>>) {
    for arg in command.get_arguments().filter(|arg| arg.is_required_set()) {
        if let Some(long) = arg.get_long() {
            args.push(format!("--{long}"));
        }
        if arg.get_action().takes_values() {
            // Backup file names and upload paths take `backup-*.tar.gz`;
            // every other free value accepts a positive integer.
            let placeholder = if ["filename", "path"].contains(&arg.get_id().as_str()) {
                "backup-1.tar.gz"
            } else {
                "1"
            };
            args.push(arg.get_possible_values().first().map_or_else(
                || placeholder.to_owned(),
                |value| value.get_name().to_owned(),
            ));
        }
    }
    if !command.is_subcommand_required_set() {
        cases.push(args.clone());
    }
    for child in command.get_subcommands() {
        if child.get_name() != "help" {
            let mut child_args = args.clone();
            child_args.push(child.get_name().to_owned());
            command_cases(child, child_args, cases);
        }
    }
}

/// Runs `argv` in-process over an in-memory upstream, counting the runtimes
/// built. Returns the exit code, stdout, stderr and that count.
fn run_counting(argv: &[String], upstream: &InMemory) -> (ExitCode, Vec<u8>, Vec<u8>, usize) {
    let built = Cell::new(0_usize);
    let runtime = || {
        built.set(built.get().saturating_add(1));
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
    };
    let client = ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .transport(upstream.clone())
        .build()
        .unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_inner(
        argv,
        Session::new(&MapEnv::new(), Connect::Client(client), runtime),
        &mut out,
        &mut err,
        &mut &b""[..],
    );
    (code, out, err, built.get())
}

fn args(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn completions_build_no_runtime() {
    let upstream = InMemory::new();
    let (code, out, err, built) =
        run_counting(&args(&["profilarr", "completions", "bash"]), &upstream);
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(String::from_utf8(out).unwrap().contains("_profilarr()"));
    assert_eq!(err, [] as [u8; 0], "{err:?}");
    assert_eq!(built, 0);
}

#[test]
fn man_builds_no_runtime() {
    let upstream = InMemory::new();
    let directory = tempfile::tempdir().unwrap();
    let pages = directory.path().join("man");
    let (code, out, err, built) = run_counting(
        &args(&["profilarr", "man", pages.to_str().unwrap()]),
        &upstream,
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(out, [] as [u8; 0], "{out:?}");
    assert_eq!(err, [] as [u8; 0], "{err:?}");
    assert!(pages.join("profilarr.1").is_file());
    assert_eq!(built, 0);
    assert_eq!(upstream.requests(), []);
}

#[test]
fn a_command_that_calls_the_api_builds_one_runtime() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&serde_json::json!([])),
    );
    let (code, out, err, built) = run_counting(
        &args(&["profilarr", "--output", "json", "arr-instances", "list"]),
        &upstream,
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(out, b"[]\n");
    assert_eq!(err, [] as [u8; 0], "{err:?}");
    assert_eq!(built, 1);
}

/// A name lookup that outlives its connect timeout keeps blocking a thread of
/// the runtime; the error must not wait for it.
#[test]
fn a_blocked_runtime_thread_does_not_hold_back_the_result() {
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let client = ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .transport(InMemory::new())
        .build()
        .unwrap();
    let started = std::time::Instant::now();
    let code =
        run_inner(
            ["profilarr", "arr-instances", "list"],
            Session::new(&MapEnv::new(), Connect::Client(client), || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                drop(runtime.spawn_blocking(move || {
                    blocked.recv_timeout(std::time::Duration::from_secs(20))
                }));
                Ok(runtime)
            }),
            &mut Vec::new(),
            &mut Vec::new(),
            &mut &b""[..],
        );
    let waited = started.elapsed();
    drop(release);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(waited < std::time::Duration::from_secs(10), "{waited:?}");
}

#[test]
fn every_command_accepts_every_output_format() {
    use clap::{Parser, ValueEnum};

    let mut command = Cli::command();
    command.build();
    let mut cases = Vec::new();
    command_cases(&command, vec!["profilarr".to_owned()], &mut cases);
    assert!(cases.len() > 20, "{cases:?}");
    for args in cases {
        for format in crate::output::OutputFormat::value_variants() {
            let format = format.to_possible_value().unwrap();
            let mut run_args = args.clone();
            run_args.extend(["--output".to_owned(), format.get_name().to_owned()]);
            if let Err(error) = Cli::try_parse_from(&run_args) {
                panic!("{run_args:?}: {error}");
            }
        }
    }
}

#[test]
fn colour_follows_the_given_environment() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/arr",
        Canned::json(&serde_json::json!([{"id": 4, "name": "Series", "type": "sonarr", "url": "http://sonarr:8989", "enabled": 1, "library_refresh_interval": 60, "created_at": "2026-07-21T12:00:00Z", "updated_at": "2026-07-21T12:00:00Z"}])),
    );
    for (env, coloured) in [
        (MapEnv::new().with("NO_COLOR", "1"), false),
        (MapEnv::new().with("CLICOLOR_FORCE", "1"), true),
        (
            MapEnv::new()
                .with("CLICOLOR_FORCE", "1")
                .with("NO_COLOR", "1"),
            false,
        ),
    ] {
        let client = ProfilarrClient::builder()
            .api_key(SecretString::from("test-key"))
            .transport(upstream.clone())
            .build()
            .unwrap();
        let mut out = Vec::new();
        let code = run_inner(
            ["profilarr", "arr-instances", "list"],
            Session::new(&env, Connect::Client(client), || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
            }),
            &mut out,
            &mut Vec::new(),
            &mut &b""[..],
        );
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(String::from_utf8_lossy(&out).contains("Series"));
        assert_eq!(out.contains(&0x1b), coloured, "{env:?}: {out:?}");
    }
}

/// Collects `path/id` for every non-global argument whose id shadows a
/// global argument declared on the command or any ancestor.
fn collisions(command: &clap::Command, path: &str, globals: &[String], found: &mut Vec<String>) {
    let mut globals = globals.to_vec();
    globals.extend(
        command
            .get_arguments()
            .filter(|arg| arg.is_global_set())
            .map(|arg| arg.get_id().to_string()),
    );
    for arg in command.get_arguments().filter(|arg| !arg.is_global_set()) {
        if globals.iter().any(|global| global == arg.get_id().as_str()) {
            found.push(format!("`{path}` argument id `{}`", arg.get_id()));
        }
    }
    for subcommand in command.get_subcommands() {
        let child = format!("{path} {}", subcommand.get_name());
        collisions(subcommand, child.trim(), &globals, found);
    }
}

#[test]
fn subcommand_arguments_do_not_reuse_global_argument_ids() {
    let mut found = Vec::new();
    collisions(&Cli::command(), "", &[], &mut found);
    assert!(
        found.is_empty(),
        "non-global arguments shadow global argument ids: {}",
        found.join(", ")
    );
}

#[test]
fn wait_help_defaults_match_core() {
    let cli = Cli::command();
    let defaults = profilarr_core::JobWaitOptions::default();
    for (group, command) in [
        ("jobs", "wait"),
        ("backups", "create"),
        ("databases", "sync"),
    ] {
        let command = cli
            .find_subcommand(group)
            .unwrap()
            .find_subcommand(command)
            .unwrap();
        for (flag, seconds) in [
            ("poll-interval", defaults.poll_interval().as_secs()),
            ("timeout", defaults.timeout().as_secs()),
        ] {
            let argument = command
                .get_arguments()
                .find(|arg| arg.get_long() == Some(flag))
                .unwrap();
            let help = argument.get_help().unwrap().to_string();
            let (_, default) = help.split_once("(default: ").unwrap();
            assert_eq!(
                default.split([';', ')']).next(),
                Some(&*seconds.to_string()),
                "{group} {} --{flag}: {help}",
                command.get_name()
            );
        }
    }
}

#[test]
fn the_top_level_names_are_the_groups_shortcuts_and_local_commands() {
    use clap::Subcommand;

    use crate::cli::Command;

    let expected = [
        "announcements",
        "arr-instances",
        "backups",
        "completions",
        "databases",
        "health",
        "jobs",
        "man",
        "settings",
        "status",
        "system",
    ];
    let updatable = Command::augment_subcommands_for_update(clap::Command::new("profilarr"));
    for command in [Cli::command(), updatable] {
        let mut names: Vec<&str> = command
            .get_subcommands()
            .map(clap::Command::get_name)
            .collect();
        names.sort_unstable();
        assert_eq!(names, expected);
    }
    for name in expected {
        assert!(Command::has_subcommand(name), "{name}");
    }
    for name in ["config", "openapi", "arr", "list"] {
        assert!(!Command::has_subcommand(name), "{name}");
    }
}

#[test]
fn updating_parsed_arguments_switches_the_command() {
    use clap::Parser;

    use crate::cli::Command;

    let mut cli = Cli::try_parse_from(["profilarr", "status"]).unwrap();
    cli.try_update_from(["profilarr", "databases", "get", "3"])
        .unwrap();
    let Command::Operation(invocation) = &cli.command else {
        panic!("expected a catalogue command");
    };
    assert_eq!(invocation.path(), ("databases", "get"));
}

/// Reads the response fixture `<name>.json` that `profilarr-core` keeps.
fn fixture(name: &str) -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../profilarr-core/tests/fixtures/v1")
        .join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Runs `argv` in-process over `client` on a runtime whose clock is paused,
/// so waits and timeouts elapse without real time passing. Returns the exit
/// code, stdout and stderr.
fn run_paused(argv: &[&str], client: ProfilarrClient) -> (ExitCode, String, String) {
    let runtime = || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_inner(
        argv,
        Session::new(&MapEnv::new(), Connect::Client(client), runtime),
        &mut out,
        &mut err,
        &mut &b""[..],
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn a_job_still_queued_when_the_wait_times_out_exits_4() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&fixture("get_job.queued")),
    );
    let client = ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .transport(upstream.clone())
        .build()
        .unwrap();
    let (code, out, err) = run_paused(
        &[
            "profilarr",
            "--output",
            "json",
            "jobs",
            "wait",
            "45",
            "--timeout",
            "1",
            "--poll-interval",
            "1",
        ],
        client,
    );
    assert_eq!(code, ExitCode::from(4));
    assert_eq!(out, "");
    assert_eq!(
        err,
        "profilarr: timed out waiting 1s for job 45\n  check it with `profilarr jobs get 45`\n"
    );
    assert!(upstream.requests().len() >= 2, "{:?}", upstream.requests());
}

#[test]
fn database_create_timeout_warns_that_the_database_may_exist() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::POST,
        "/api/v1/databases",
        Canned::json(&fixture("create_database")).with_delay(std::time::Duration::from_secs(3)),
    );
    let client = ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .transfer_timeout(std::time::Duration::from_secs(1))
        .transport(upstream.clone())
        .build()
        .unwrap();
    let (code, out, err) = run_paused(
        &[
            "profilarr",
            "databases",
            "create",
            "--name",
            "Dictionarry",
            "--repository-url",
            "https://github.com/Dictionarry-Hub/database",
        ],
        client,
    );
    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(out, "");
    for expected in [
        "request timed out (raise PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS)",
        "Profilarr may still have created the database",
        "`profilarr databases list`",
    ] {
        assert!(err.contains(expected), "{expected}: {err}");
    }
    assert_eq!(upstream.requests().len(), 1);
}

/// Runs `profilarr <flags> health` loading configuration from `env` plus an
/// isolated `config.toml` holding `file`, with the configured client's
/// requests answered in memory. Returns the stderr.
fn configured_health_stderr(flags: &[&str], env: &MapEnv, file: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.toml");
    std::fs::write(&path, file).unwrap();
    let env = env
        .clone()
        .with("PROFILARR_CONFIG", path.display().to_string());
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::json(&fixture("get_health")),
    );
    let connect = Connect::Config(Box::new(move |config: &profilarr_core::Config| {
        ProfilarrClient::builder()
            .base_url(config.base_url.clone())
            .transport(upstream)
            .build()
    }));
    let mut argv = vec!["profilarr"];
    argv.extend(flags);
    argv.push("health");
    let mut err = Vec::new();
    let code = run_inner(
        argv,
        Session::new(&env, connect, || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
        }),
        &mut Vec::new(),
        &mut err,
        &mut &b""[..],
    );
    assert_eq!(code, ExitCode::SUCCESS);
    String::from_utf8(err).unwrap()
}

#[test]
fn the_configured_log_level_enables_debug_events() {
    let quiet = configured_health_stderr(&[], &MapEnv::new(), "");
    assert!(!quiet.contains("DEBUG"), "{quiet}");
    let debug =
        configured_health_stderr(&[], &MapEnv::new().with("PROFILARR_LOG_LEVEL", "debug"), "");
    assert!(debug.contains("DEBUG"), "{debug}");
    assert!(debug.contains("elapsed_ms"), "{debug}");
}

#[test]
fn a_flag_beats_the_configured_log_level() {
    let file = "[log]\nlevel = \"debug\"\n";
    let quiet = configured_health_stderr(&["-q"], &MapEnv::new(), file);
    assert!(!quiet.contains("DEBUG"), "{quiet}");
    let from_file = configured_health_stderr(&[], &MapEnv::new(), file);
    assert!(from_file.contains("DEBUG"), "{from_file}");
}

#[test]
fn an_invalid_log_level_warns_once_and_is_ignored() {
    let err = configured_health_stderr(&[], &MapEnv::new().with("PROFILARR_LOG_LEVEL", "loud"), "");
    assert_eq!(err.matches("not a valid log level").count(), 1, "{err}");
    assert!(!err.contains("loud"), "{err}");
    assert!(!err.contains("DEBUG"), "{err}");
}

#[test]
fn logs_to_a_pipe_carry_no_escape_bytes() {
    let err =
        configured_health_stderr(&[], &MapEnv::new().with("PROFILARR_LOG_LEVEL", "trace"), "");
    assert!(err.contains("DEBUG"), "{err}");
    assert!(!err.contains('\u{1b}'), "{err:?}");
}
