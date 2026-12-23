//! Runs the CLI in process against an in-memory upstream or an injected
//! environment, with plain in-memory streams.

use std::io;
use std::process::ExitCode;

use profilarr_cli::{Input, Output, Prebuilt, run_with_client, run_with_env};
use profilarr_core::env::MapEnv;
use profilarr_core::testing::InMemory;
use profilarr_core::{ProfilarrClient, SecretString};

/// The environment every in-process run starts from: no colour and a fixed
/// time zone, whatever the developer's shell exports.
pub(crate) fn env() -> MapEnv {
    MapEnv::new().with("NO_COLOR", "1").with("TZ", "UTC")
}

/// A client answered by `upstream`.
#[expect(
    clippy::unwrap_used,
    reason = "a client over the in-memory transport needs only an API key"
)]
pub(crate) fn client(upstream: &InMemory) -> ProfilarrClient {
    ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .transport(upstream.clone())
        .build()
        .unwrap()
}

/// What one run wrote and how it exited.
pub(crate) struct Ran {
    pub(crate) code: ExitCode,
    pub(crate) out: String,
    pub(crate) err: String,
}

impl Ran {
    #[expect(
        clippy::unwrap_used,
        reason = "the CLI writes only UTF-8 to its streams"
    )]
    pub(crate) fn new(code: ExitCode, out: Vec<u8>, err: Vec<u8>) -> Self {
        Self {
            code,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    /// Asserts the exit code is `expected`, showing stderr when it is not.
    pub(crate) fn assert_code(&self, expected: u8) -> &Self {
        assert_eq!(
            format!("{:?}", self.code),
            format!("{:?}", ExitCode::from(expected)),
            "stderr: {}",
            self.err
        );
        self
    }
}

/// `profilarr` followed by `args`.
pub(crate) fn argv(args: &[&str]) -> Vec<String> {
    std::iter::once("profilarr")
        .chain(args.iter().copied())
        .map(str::to_owned)
        .collect()
}

/// Runs `profilarr args...` against `upstream` with empty, non-terminal stdin.
pub(crate) fn run(args: &[&str], upstream: &InMemory) -> Ran {
    run_with_stdin(args, upstream, &mut &b""[..])
}

/// Runs `profilarr args...` against `upstream` reading `stdin`.
pub(crate) fn run_with_stdin(args: &[&str], upstream: &InMemory, stdin: &mut impl Input) -> Ran {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_client(
        argv(args),
        Prebuilt::new(client(upstream), &env()),
        &mut out,
        &mut err,
        stdin,
    );
    Ran::new(code, out, err)
}

/// Runs `profilarr args...` loading configuration from `env` alone.
pub(crate) fn run_env(args: &[&str], env: &MapEnv) -> Ran {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with_env(argv(args), env, &mut out, &mut err, &mut &b""[..]);
    Ran::new(code, out, err)
}

/// An environment whose config file is an empty file in `directory`, so no
/// developer config is read.
#[expect(
    clippy::unwrap_used,
    reason = "test setup must create an isolated config file"
)]
pub(crate) fn isolated_env(directory: &tempfile::TempDir) -> MapEnv {
    let config = directory.path().join("config.toml");
    std::fs::write(&config, "").unwrap();
    env().with("PROFILARR_CONFIG", config.display().to_string())
}

/// An output that fails every write with `error`.
pub(crate) struct FailingOutput(pub(crate) fn() -> io::Error);

impl io::Write for FailingOutput {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err((self.0)())
    }
    fn flush(&mut self) -> io::Result<()> {
        Err((self.0)())
    }
}

impl Output for FailingOutput {}

/// Runs `profilarr args...` against `upstream` with stdout failing as
/// `error` does; returns the exit code and stderr.
#[expect(
    clippy::unwrap_used,
    reason = "the CLI writes only UTF-8 to its streams"
)]
pub(crate) fn run_failing(
    args: &[&str],
    upstream: &InMemory,
    error: fn() -> io::Error,
) -> (ExitCode, String) {
    let mut err = Vec::new();
    let code = run_with_client(
        argv(args),
        Prebuilt::new(client(upstream), &env()),
        &mut FailingOutput(error),
        &mut err,
        &mut &b""[..],
    );
    (code, String::from_utf8(err).unwrap())
}
