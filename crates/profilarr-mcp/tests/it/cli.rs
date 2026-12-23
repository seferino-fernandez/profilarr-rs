//! The `profilarr-mcp` command line: its help in process, and the behaviours
//! only the process has (startup, completion hooks, man pages and the stdio
//! transport) through the real binary with a cleared environment.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use assert_cmd::Command;
use predicates::str::contains;
use serde_json::{Value, json};

/// The binary with a cleared environment, so nothing from the developer's
/// shell reaches it; coverage runs keep their profile output path.
fn profilarr_mcp() -> Command {
    let mut command = Command::new(assert_cmd::cargo::cargo_bin!("profilarr-mcp"));
    command
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|value| ("LLVM_PROFILE_FILE", value)));
    command
}

fn long_help() -> String {
    profilarr_mcp::command().render_long_help().to_string()
}

#[test]
fn help_lists_verbosity_flags() {
    let help = long_help();
    assert!(help.contains("--verbose"), "{help}");
    assert!(help.contains("--quiet"), "{help}");
}

#[test]
fn help_lists_no_transport_flag() {
    let help = long_help();
    assert!(!help.contains("--transport"), "{help}");
}

#[test]
fn missing_config_flag_file_fails_at_startup() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("typo.toml");
    profilarr_mcp()
        .arg("--config")
        .arg(&missing)
        .assert()
        .code(1)
        .stderr(format!(
            "profilarr-mcp: config file {} does not exist\n",
            missing.display()
        ));
}

/// Runs the server with the config file `config`, `env`, and closed stdin.
fn run_with_config(config: &Path, env: &[(&str, &str)]) -> assert_cmd::assert::Assert {
    profilarr_mcp()
        .env("PROFILARR_CONFIG", config)
        .envs(env.iter().copied())
        .write_stdin("")
        .timeout(Duration::from_secs(30))
        .assert()
}

#[test]
fn a_bad_config_prints_one_public_line_and_exits_1() {
    for (toml, env) in [
        (
            "base_url = \"ftp://example.test\"\napi_key = \"test-key\"\n",
            &[][..],
        ),
        ("[mcp]\nconfirm_destructive = \"sometimes\"\n", &[][..]),
        (
            "",
            &[
                ("PROFILARR_API_KEY", "test-key"),
                ("PROFILARR_MCP_CONFIRM_DESTRUCTIVE", "maybe"),
            ][..],
        ),
        ("", &[("PROFILARR_API_KEY", " ")][..]),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let config = directory.path().join("config.toml");
        std::fs::write(&config, toml).unwrap();
        let output = run_with_config(&config, env).code(1).get_output().clone();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(stderr.lines().count(), 1, "{toml:?}: {stderr}");
        assert!(stderr.starts_with("profilarr-mcp: "), "{toml:?}: {stderr}");
        assert!(output.stdout.is_empty(), "{toml:?}");
    }
}

#[test]
fn an_invalid_configured_log_level_warns_once_and_serves() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("config.toml");
    std::fs::write(&config, "[log]\nlevel = \"loud\"\n").unwrap();
    let output = run_with_config(&config, &[]).get_output().clone();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr
            .matches(
                "the configured log level (PROFILARR_LOG_LEVEL or [log] level) is not a valid level"
            )
            .count(),
        1,
        "{stderr}"
    );
    assert!(!stderr.contains("loud"), "{stderr}");
    assert!(stderr.contains("profilarr-mcp starting"), "{stderr}");
}

/// The one test of the real binary over stdio: it starts without an
/// upstream or an API key, answers `initialize` and `tools/list`, and exits
/// cleanly when stdin closes.
#[test]
fn stdio_initializes_lists_tools_and_exits_cleanly() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("config.toml");
    std::fs::write(&config, "").unwrap();
    let mut child = std::process::Command::new(assert_cmd::cargo::cargo_bin!("profilarr-mcp"))
        .env_clear()
        .envs(std::env::var_os("LLVM_PROFILE_FILE").map(|value| ("LLVM_PROFILE_FILE", value)))
        .env("PROFILARR_CONFIG", &config)
        .arg("-vv")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    // Sends `messages` and reads the one response the last of them gets.
    let mut exchange = |messages: &[Value]| {
        for message in messages {
            writeln!(stdin, "{message}").unwrap();
        }
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    };

    let initialized = exchange(&[json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "smoke", "version": "0"}
        }
    })]);
    assert_eq!(
        initialized["result"]["serverInfo"]["name"], "profilarr-mcp",
        "{initialized}"
    );
    let listed = exchange(&[
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
    ]);
    assert_eq!(listed["id"], 2, "{listed}");
    assert_eq!(
        listed["result"]["tools"].as_array().unwrap().len(),
        18,
        "{listed}"
    );

    drop(exchange);
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{:?}: {stderr}", output.status);
    assert!(stderr.contains("profilarr-mcp starting"), "{stderr}");
}

#[test]
fn completions_generates_static_script() {
    profilarr_mcp()
        .args(["completions", "bash"])
        .assert()
        .success()
        .stdout(contains("profilarr-mcp"));
}

#[test]
fn completions_generates_nushell_script() {
    profilarr_mcp()
        .args(["completions", "nushell"])
        .assert()
        .success()
        .stdout(contains("export extern profilarr-mcp"));
}

#[test]
fn man_generates_pages() {
    let directory = tempfile::tempdir().unwrap();
    let pages = directory.path().join("man");
    profilarr_mcp().arg("man").arg(&pages).assert().success();
    assert!(pages.join("profilarr-mcp.1").is_file());
}

#[test]
fn dynamic_completion_registration() {
    // With COMPLETE set and no completion arguments, the binary prints its
    // registration script.
    profilarr_mcp()
        .env("COMPLETE", "bash")
        .assert()
        .success()
        .stdout(contains("COMPLETE"));
}
