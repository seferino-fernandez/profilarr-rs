//! The `profilarr-mcp` command line: its help in process, and the behaviours
//! only the process has (startup, completion hooks, man pages and the stdio
//! transport) through the real binary with a cleared environment.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use assert_cmd::Command;
use predicates::str::{contains, starts_with};
use serde_json::{Value, json};
use tempfile::TempDir;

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

/// A config file holding `toml`, and the directory that keeps it until dropped.
fn config_file(toml: &str) -> (TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("config.toml");
    std::fs::write(&config, toml).unwrap();
    (directory, config)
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
        let (_directory, config) = config_file(toml);
        let output = run_with_config(&config, env).code(1).get_output().clone();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(stderr.lines().count(), 1, "{toml:?}: {stderr}");
        assert!(stderr.starts_with("profilarr-mcp: "), "{toml:?}: {stderr}");
        assert!(output.stdout.is_empty(), "{toml:?}");
    }
}

#[test]
fn an_invalid_configured_log_level_warns_once_and_serves() {
    let (_directory, config) = config_file("[log]\nlevel = \"loud\"\n");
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

#[test]
fn an_invalid_rust_log_warns_once_and_a_blank_one_counts_as_unset() {
    let (_directory, config) = config_file("");
    for (filter, warnings) in [("profilarr_mcp=loud", 1), ("", 0), (" ", 0)] {
        let output = run_with_config(&config, &[("RUST_LOG", filter)])
            .get_output()
            .clone();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr.matches("RUST_LOG is not a valid log filter").count(),
            warnings,
            "{filter:?}: {stderr}"
        );
        assert!(!stderr.contains("loud"), "{stderr}");
        assert!(
            stderr.contains("profilarr-mcp starting"),
            "{filter:?}: {stderr}"
        );
    }
}

#[test]
fn logs_to_a_pipe_carry_no_escape_bytes() {
    let (_directory, config) = config_file("");
    let output = run_with_config(&config, &[]).get_output().clone();
    assert_ne!(output.stderr, [] as [u8; 0]);
    assert!(
        !output.stderr.contains(&0x1b),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The levels count from the default, `info`.
#[test]
fn verbosity_flags_count_up_and_down_from_info() {
    let (_directory, config) = config_file("[log]\nlevel = \"error\"\n");
    for (flag, starting) in [("-v", true), ("-q", false)] {
        let output = profilarr_mcp()
            .env("PROFILARR_CONFIG", &config)
            .arg(flag)
            .write_stdin("")
            .timeout(Duration::from_secs(30))
            .output()
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr.contains("profilarr-mcp starting"),
            starting,
            "{flag}: {stderr}"
        );
    }
}

/// The request that opens an MCP session.
fn initialize() -> Value {
    json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "smoke", "version": "0"}
        }
    })
}

/// Answers one request with HTTP 400 on a loopback port, once `until` has
/// arrived, and returns the server's base URL.
fn reject_one_request(until: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _peer) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut chunk = [0_u8; 1024];
        while !String::from_utf8_lossy(&request).contains(until) {
            let read = stream.read(&mut chunk).unwrap();
            assert_ne!(read, 0, "the request ended before {until}");
            request.extend_from_slice(&chunk[..read]);
        }
        let body = r#"{"message":"clone failed"}"#;
        write!(
            stream,
            "HTTP/1.1 400 Bad Request\r\ncontent-type: application/json\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    base_url
}

/// A call that submits the token `ghp_sentinel`.
fn create_database_call() -> Value {
    json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {
            "name": "profilarr_create_database",
            "arguments": {
                "name": "Main",
                "repository_url": "https://example.test/database.git",
                "personal_access_token": "ghp_sentinel"
            }
        }
    })
}

/// The client sends the token in every way the library handles differently:
/// before the first request, on a line that is not JSON, in a message that is
/// not JSON-RPC, and in a call that reaches Profilarr.
#[test]
fn no_log_level_records_a_submitted_token_or_the_api_key() {
    let (_directory, config) = config_file("");
    let call = create_database_call();
    let messages = [
        json!({"jsonrpc": "2.0", "method": "notifications/custom", "params": call["params"]})
            .to_string(),
        initialize().to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        format!("{call},"),
        json!([call]).to_string(),
        call.to_string(),
    ]
    .join("\n");
    for level in ["PROFILARR_LOG_LEVEL", "RUST_LOG"] {
        let output = profilarr_mcp()
            .env("PROFILARR_CONFIG", &config)
            .env("PROFILARR_BASE_URL", reject_one_request("ghp_sentinel"))
            .env("PROFILARR_API_KEY", "key-sentinel")
            .env(level, "trace")
            .env("NO_COLOR", "1")
            .write_stdin(format!("{messages}\n"))
            .timeout(Duration::from_secs(30))
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stdout.contains("clone failed"), "{level}: {stdout}{stderr}");
        assert!(
            stderr.contains("rmcp::service: Service started as server"),
            "{level}: {stderr}"
        );
        assert!(stderr.contains("status=400"), "{level}: {stderr}");
        for secret in ["ghp_sentinel", "key-sentinel"] {
            assert!(!stderr.contains(secret), "{level}: {stderr}");
        }
    }
}

#[test]
fn a_session_that_does_not_open_with_a_request_fails_without_quoting_it() {
    let (_directory, config) = config_file("");
    let response = json!({
        "jsonrpc": "2.0", "id": 1, "result": create_database_call()["params"]
    });
    profilarr_mcp()
        .env("PROFILARR_CONFIG", &config)
        .arg("--quiet")
        .write_stdin(format!("{response}\n"))
        .timeout(Duration::from_secs(30))
        .assert()
        .code(1)
        .stderr("profilarr-mcp: the client's first message was not a request\n");
}

/// The real binary starts without an upstream or an API key, answers
/// `initialize` and `tools/list`, and exits cleanly when stdin closes.
#[test]
fn stdio_initializes_lists_tools_and_exits_cleanly() {
    let (_directory, config) = config_file("");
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

    let initialized = exchange(&[initialize()]);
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
fn completions_for_a_reader_that_is_gone_are_a_success() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = std::process::Command::new(assert_cmd::cargo::cargo_bin!("profilarr-mcp"))
        .args(["completions", "bash"])
        .stdout(writer)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
        .wait_with_output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stderr, [] as [u8; 0]);
}

#[test]
fn man_pages_that_cannot_be_written_name_the_directory() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("file");
    std::fs::write(&file, b"").unwrap();
    let pages = file.join("man1");
    profilarr_mcp()
        .arg("man")
        .arg(&pages)
        .assert()
        .code(1)
        .stderr(starts_with(format!(
            "profilarr-mcp: could not write man pages to {}: ",
            pages.display()
        )));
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
