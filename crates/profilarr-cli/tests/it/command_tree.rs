//! The command tree the catalogue generates, its global options, the
//! destructive gate and logging, driven in-process.

use std::collections::BTreeSet;
use std::io::{self, Read};
use std::process::ExitCode;

use profilarr_catalog::mcp::McpOperation;
use profilarr_catalog::{Adapters, Operation, Visitor, visit};
use profilarr_cli::{Input, Prebuilt, command, run_with_client};
use profilarr_core::Method;
use profilarr_core::testing::{Canned, InMemory, StatusCode};

use crate::common::{client, env};

/// The operations the CLI runs but the MCP server does not.
const CLI_ONLY: [&str; 3] = ["jobs wait", "backups download", "backups upload"];

/// Every `group leaf` path below a top-level group.
fn cli_leaves() -> BTreeSet<String> {
    let mut leaves = BTreeSet::new();
    for group in command().get_subcommands() {
        for leaf in group.get_subcommands() {
            assert!(
                leaf.get_subcommands().next().is_none(),
                "{} {} nests below a leaf",
                group.get_name(),
                leaf.get_name()
            );
            leaves.insert(format!("{} {}", group.get_name(), leaf.get_name()));
        }
    }
    leaves
}

#[derive(Default)]
struct Faces {
    cli: BTreeSet<String>,
    mcp: BTreeSet<String>,
}

impl Visitor for Faces {
    fn operation<O: Operation>(&mut self) {
        let face = O::SPEC.adapters.cli();
        self.cli.insert(format!("{} {}", face.group, face.name));
    }

    fn mcp<O: McpOperation>(&mut self) {
        let face = O::SPEC.adapters.cli();
        self.mcp.insert(format!("{} {}", face.group, face.name));
    }
}

#[test]
fn the_cli_leaves_are_the_catalogue_faces_and_mcp_covers_the_rest() {
    let mut faces = Faces::default();
    visit(&mut faces);
    assert_eq!(cli_leaves(), faces.cli);
    let mut covered = faces.mcp.clone();
    covered.extend(CLI_ONLY.map(str::to_owned));
    assert_eq!(covered, faces.cli);
    assert_eq!(faces.mcp.len() + CLI_ONLY.len(), faces.cli.len());
}

#[test]
fn every_cli_only_operation_says_why() {
    struct CliOnly(BTreeSet<String>);
    impl Visitor for CliOnly {
        fn operation<O: Operation>(&mut self) {
            if let Adapters::CliOnly { cli, reason } = O::SPEC.adapters {
                assert_ne!(reason, "");
                self.0.insert(format!("{} {}", cli.group, cli.name));
            }
        }
    }
    let mut cli_only = CliOnly(BTreeSet::new());
    visit(&mut cli_only);
    assert_eq!(cli_only.0, CLI_ONLY.map(str::to_owned).into());
}

#[test]
fn the_command_tree_passes_clap_debug_assertions() {
    command().debug_assert();
}

/// Renders the long help of the command at `path`.
#[expect(clippy::unwrap_used, reason = "every path given names a command")]
fn long_help(path: &[&str]) -> String {
    let mut root = command();
    root.build();
    let mut current = &mut root;
    for name in path {
        current = current.find_subcommand_mut(name).unwrap();
    }
    current.render_long_help().to_string()
}

#[test]
fn every_leaf_help_shows_the_global_options_with_their_variables() {
    let leaves = cli_leaves();
    assert!(leaves.len() > 15, "{leaves:?}");
    for leaf in &leaves {
        let path: Vec<&str> = leaf.split(' ').collect();
        let help = long_help(&path);
        assert!(help.contains("Global options:"), "{leaf}:\n{help}");
        for hint in [
            "[env: PROFILARR_BASE_URL]",
            "[env: PROFILARR_API_KEY]",
            "[env: PROFILARR_CONFIG]",
        ] {
            assert!(help.contains(hint), "{leaf} lacks {hint}:\n{help}");
        }
        for flag in ["-o, --output", "-y, --yes", "-v, --verbose", "-q, --quiet"] {
            assert!(help.contains(flag), "{leaf} lacks {flag}:\n{help}");
        }
    }
}

#[test]
fn the_main_commands_show_examples_in_long_help() {
    for path in [
        ["databases", "create"],
        ["databases", "sync"],
        ["backups", "create"],
        ["backups", "download"],
        ["settings", "update"],
        ["jobs", "wait"],
    ] {
        let help = long_help(&path);
        assert!(help.contains("Examples:"), "{path:?}:\n{help}");
        assert!(
            help.contains(&format!("profilarr {} {}", path[0], path[1])),
            "{path:?}:\n{help}"
        );
    }
}

#[test]
fn the_shortcuts_run_the_system_operations() {
    for argv in [
        &["profilarr", "--output", "json", "health"][..],
        &["profilarr", "--output", "json", "system", "health"],
    ] {
        let upstream = InMemory::new();
        upstream.respond(
            Method::GET,
            "/api/v1/health",
            Canned::json(&crate::common::fixture("get_health")),
        );
        let (code, _, err) = run(argv, &upstream, &mut &b""[..]);
        assert_exit(code, ExitCode::SUCCESS);
        assert_eq!(err, "", "{argv:?}");
        assert_eq!(upstream.requests().len(), 1, "{argv:?}");
    }
}

#[test]
fn no_args_prints_short_help_to_stderr_and_exits_2() {
    let upstream = InMemory::new();
    let (code, out, err) = run(&["profilarr"], &upstream, &mut &b""[..]);
    assert_exit(code, ExitCode::from(2));
    assert_eq!(out, "");
    assert!(err.contains("Usage: profilarr"), "{err}");
    assert!(err.contains("Commands:"), "{err}");
    assert!(err.contains("status"), "{err}");
    assert_eq!(upstream.requests(), []);
}

#[test]
fn a_group_without_a_verb_prints_help_and_exits_2() {
    for group in command().get_subcommands() {
        if group.get_subcommands().next().is_none() {
            continue;
        }
        let name = group.get_name();
        let upstream = InMemory::new();
        let (code, out, err) = run(&["profilarr", name], &upstream, &mut &b""[..]);
        assert_exit(code, ExitCode::from(2));
        assert_eq!(out, "", "{name}");
        assert!(err.contains("Usage: profilarr"), "{name}: {err}");
        assert!(err.contains("Commands:"), "{name}: {err}");
        assert_eq!(upstream.requests(), [], "{name}");
    }
}

#[test]
fn config_is_an_unknown_command() {
    let upstream = InMemory::new();
    let (code, _, err) = run(&["profilarr", "config"], &upstream, &mut &b""[..]);
    assert_exit(code, ExitCode::from(2));
    assert!(err.contains("unrecognized subcommand 'config'"), "{err}");
}

#[test]
fn the_renamed_groups_replace_the_old_names() {
    for old in [
        &["profilarr", "arr", "list"][..],
        &["profilarr", "openapi"],
        &["profilarr", "backups", "settings"],
    ] {
        let upstream = InMemory::new();
        let (code, _, _) = run(old, &upstream, &mut &b""[..]);
        assert_exit(code, ExitCode::from(2));
        assert_eq!(upstream.requests(), [], "{old:?}");
    }
}

/// Stdin that claims to be a terminal and holds `answer`.
struct Terminal(&'static [u8]);

impl Read for Terminal {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Input for Terminal {
    fn is_terminal(&self) -> bool {
        true
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "the CLI writes only UTF-8 to its streams"
)]
fn run(argv: &[&str], upstream: &InMemory, stdin: &mut impl Input) -> (ExitCode, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_client(
        argv,
        Prebuilt::new(client(upstream), &env()),
        &mut out,
        &mut err,
        stdin,
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn assert_exit(actual: ExitCode, expected: ExitCode) {
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
}

fn delete_upstream() -> InMemory {
    let upstream = InMemory::new();
    upstream.respond(
        Method::DELETE,
        "/api/v1/databases/{id}",
        Canned::status(StatusCode::NO_CONTENT),
    );
    upstream
}

const DELETE: [&str; 5] = ["profilarr", "--output", "json", "databases", "delete"];

fn delete_argv(extra: &[&'static str]) -> Vec<&'static str> {
    let mut argv = DELETE.to_vec();
    argv.push("3");
    argv.extend(extra);
    argv
}

#[test]
fn a_destructive_command_without_a_terminal_or_yes_is_refused_with_exit_2() {
    let upstream = delete_upstream();
    let (code, out, err) = run(&delete_argv(&[]), &upstream, &mut &b"y\n"[..]);
    assert_exit(code, ExitCode::from(2));
    assert_eq!(out, "");
    assert_eq!(
        err,
        "profilarr: databases delete is destructive; pass --yes to run it without a terminal\n"
    );
    assert_eq!(upstream.requests(), []);
}

#[test]
fn yes_runs_a_destructive_command_without_asking() {
    for flag in ["--yes", "-y"] {
        let upstream = delete_upstream();
        let (code, _, err) = run(&delete_argv(&[flag]), &upstream, &mut &b""[..]);
        assert_exit(code, ExitCode::SUCCESS);
        assert_eq!(err, "", "{flag}");
        let requests = upstream.requests();
        assert_eq!(requests.len(), 1, "{flag}");
        assert_eq!(requests[0].method, Method::DELETE);
        assert_eq!(requests[0].path, ["api", "v1", "databases", "3"]);
    }
}

#[test]
fn a_terminal_answering_no_aborts_with_exit_1_and_sends_nothing() {
    for answer in [&b"n\n"[..], b"\n", b"", b"nope\n"] {
        let upstream = delete_upstream();
        let (code, out, err) = run(&delete_argv(&[]), &upstream, &mut Terminal(answer));
        assert_exit(code, ExitCode::FAILURE);
        assert_eq!(out, "");
        assert!(err.ends_with("[y/N] profilarr: aborted\n"), "{err:?}");
        assert_eq!(upstream.requests(), [], "{answer:?}");
    }
}

#[test]
fn a_terminal_answering_yes_sends_the_delete() {
    for answer in [&b"y\n"[..], b"Y\n", b"yes\n", b"y", b"y\nlater input\n"] {
        let upstream = delete_upstream();
        let (code, out, err) = run(&delete_argv(&[]), &upstream, &mut Terminal(answer));
        assert_exit(code, ExitCode::SUCCESS);
        assert_eq!(
            err,
            "profilarr: databases delete: Permanently unlink one configuration database. Proceed? [y/N] "
        );
        assert!(out.contains("\"databaseIds\""), "{out}");
        assert_eq!(upstream.requests().len(), 1, "{answer:?}");
    }
}

#[test]
fn every_destructive_command_is_gated_and_no_other_is() {
    let gated = ["databases delete", "backups delete", "settings update"];
    let mut root = command();
    root.build();
    for leaf in cli_leaves() {
        let mut argv = vec!["profilarr".to_owned()];
        argv.extend(leaf.split(' ').map(str::to_owned));
        let target = root
            .find_subcommand(leaf.split(' ').next().unwrap())
            .and_then(|group| group.find_subcommand(leaf.split(' ').nth(1).unwrap()))
            .unwrap();
        for arg in target.get_arguments().filter(|arg| arg.is_required_set()) {
            if arg.get_long().is_none() {
                let value = if ["filename", "path"].contains(&arg.get_id().as_str()) {
                    "backup-1.tar.gz"
                } else {
                    "1"
                };
                argv.push(value.to_owned());
            }
        }
        let directory = tempfile::tempdir().unwrap();
        if leaf == "backups download" {
            let dest = directory.path().join("archive.tar.gz");
            argv.extend(["--dest".to_owned(), dest.display().to_string()]);
        }
        if leaf == "settings update" {
            argv.extend(["--retention-days".to_owned(), "7".to_owned()]);
        }
        let upstream = InMemory::new();
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        let (_, _, err) = run(&argv, &upstream, &mut &b""[..]);
        assert_eq!(
            err.contains("is destructive"),
            gated.contains(&leaf.as_str()),
            "{leaf}: {err}"
        );
    }
}

/// Runs `profilarr -q health` over an in-memory upstream with `RUST_LOG`
/// set to `directives` in the run's environment, returning the stderr.
#[expect(
    clippy::unwrap_used,
    reason = "the CLI writes only UTF-8 to its streams"
)]
fn quiet_health_stderr(directives: &str) -> String {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::json(&crate::common::fixture("get_health")),
    );
    let mut err = Vec::new();
    let code = run_with_client(
        ["profilarr", "-q", "health"],
        Prebuilt::new(client(&upstream), &env().with("RUST_LOG", directives)),
        &mut Vec::new(),
        &mut err,
        &mut &b""[..],
    );
    assert_exit(code, ExitCode::SUCCESS);
    String::from_utf8(err).unwrap()
}

#[test]
fn rust_log_in_the_run_environment_beats_the_verbosity_flags() {
    let err = quiet_health_stderr("profilarr_core=debug");
    assert!(err.contains("DEBUG"), "{err}");
    assert!(err.contains("elapsed_ms"), "{err}");
}

#[test]
fn an_invalid_rust_log_warns_once_and_falls_back_to_the_chosen_level() {
    let err = quiet_health_stderr("profilarr_core=loud");
    assert_eq!(
        err,
        "profilarr: warning: RUST_LOG is not a valid log filter and is ignored\n"
    );
}

#[test]
fn a_blank_rust_log_counts_as_unset() {
    assert_eq!(quiet_health_stderr(" "), "");
}
