//! Configuration diagnostics, read from an injected environment.

use crate::common::{isolated_env, run_env};

#[test]
fn missing_api_key_file_names_path_and_os_error_once() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing-api-key");
    let os_error = std::fs::read_to_string(&missing).unwrap_err().to_string();
    let ran = run_env(
        &["status"],
        &isolated_env(&directory).with("PROFILARR_API_KEY_FILE", missing.display().to_string()),
    );
    ran.assert_code(1);
    assert_eq!(
        ran.err.matches(&*missing.to_string_lossy()).count(),
        1,
        "{}",
        ran.err
    );
    assert_eq!(ran.err.matches(&os_error).count(), 1, "{}", ran.err);
}

#[test]
fn missing_api_key_file_names_the_variable() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing").display().to_string();
    let ran = run_env(
        &["status"],
        &isolated_env(&directory).with("PROFILARR_API_KEY_FILE", missing),
    );
    ran.assert_code(1);
    assert!(ran.err.contains("PROFILARR_API_KEY_FILE"), "{}", ran.err);
}

#[test]
fn blank_api_key_flag_is_rejected_even_with_a_key_in_the_environment() {
    let directory = tempfile::tempdir().unwrap();
    let ran = run_env(
        &["--api-key", " ", "status"],
        &isolated_env(&directory).with("PROFILARR_API_KEY", "env-key"),
    );
    ran.assert_code(1);
    assert!(
        ran.err.contains("the API key from --api-key is empty"),
        "{}",
        ran.err
    );
}

#[test]
fn invalid_timeout_names_the_variable_but_not_the_value() {
    let directory = tempfile::tempdir().unwrap();
    let ran = run_env(
        &["status"],
        &isolated_env(&directory)
            .with("PROFILARR_API_KEY", "test-key")
            .with("PROFILARR_HTTP_TIMEOUT_SECS", "abc"),
    );
    ran.assert_code(1);
    assert!(
        ran.err.contains("PROFILARR_HTTP_TIMEOUT_SECS"),
        "{}",
        ran.err
    );
    assert!(!ran.err.contains("abc"), "{}", ran.err);
}
