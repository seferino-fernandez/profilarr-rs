//! Parses arguments, checks them, runs the chosen command and emits its outcome.

use std::ffi::OsString;
use std::io;
use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use profilarr_core::env::{Env, SystemEnv};
use profilarr_core::{Config, ProfilarrClient};
use tokio::runtime::Runtime;

use crate::cli::{Cli, Command, Local};
use crate::commands::{completions, confirm, man};
use crate::error::CliError;
use crate::logging;
use crate::outcome::{self, Outcome};
use crate::output::{Look, colour};
use crate::{Input, Output};

/// Returns the CLI command tree, for shell completion and documentation tools.
#[must_use]
pub fn command() -> clap::Command {
    Cli::command()
}

/// Runs the CLI with `argv` (program name first) against the given streams,
/// reading configuration variables from the process environment.
///
/// Command output goes to `out` and errors to `err`; `stdin` is the input
/// stream. Commands that call the API build their own current-thread Tokio
/// runtime; the `completions` and `man` commands and `--help` build none. Log
/// events go to `err` as they happen. A `backups download` handles Ctrl-C
/// itself, to remove its partial file, and so does a `--wait`, to name its job;
/// both leave the handler installed.
///
/// # Panics
///
/// Panics when a command that calls the API is run from inside a Tokio
/// runtime.
pub fn run<I, T>(
    argv: I,
    out: &mut impl Output,
    err: &mut impl Output,
    stdin: &mut impl Input,
) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    run_with_env(argv, &SystemEnv, out, err, stdin)
}

/// Runs the CLI like [`run`], reading configuration variables, the colour
/// variables (`NO_COLOR`, `CLICOLOR_FORCE`, `CLICOLOR`, `TERM`) and
/// `RUST_LOG` from `env` instead of the process environment.
///
/// The HTTP proxy variables are still read from the process.
///
/// # Panics
///
/// Panics like [`run`].
pub fn run_with_env<I, T>(
    argv: I,
    env: &impl Env,
    out: &mut impl Output,
    err: &mut impl Output,
    stdin: &mut impl Input,
) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    run_inner(
        argv,
        Session::new(env, Connect::config(), current_thread),
        out,
        err,
        stdin,
    )
}

/// A prebuilt client for [`run_with_client`], and the environment the run
/// reads its colour variables and `RUST_LOG` from.
#[derive(Debug)]
pub struct Prebuilt<'e, E> {
    client: ProfilarrClient,
    env: &'e E,
}

impl<'e, E: Env> Prebuilt<'e, E> {
    /// Runs commands against `client`, reading the run's environment from
    /// `env`.
    pub const fn new(client: ProfilarrClient, env: &'e E) -> Self {
        Self { client, env }
    }
}

/// Runs the CLI like [`run_with_env`] against the prebuilt client in
/// `prebuilt`.
///
/// No configuration is loaded, so `--config`, `--base-url` and `--api-key`
/// have no effect and the log level comes from `-v`/`-q` or `RUST_LOG`
/// alone. Give it a client over `profilarr_core::testing::InMemory` (the
/// `test-util` feature) to run commands without a network.
///
/// # Panics
///
/// Panics like [`run`].
pub fn run_with_client<I, T, E>(
    argv: I,
    prebuilt: Prebuilt<'_, E>,
    out: &mut impl Output,
    err: &mut impl Output,
    stdin: &mut impl Input,
) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    E: Env,
{
    let Prebuilt { client, env } = prebuilt;
    run_inner(
        argv,
        Session::new(env, Connect::Client(client), current_thread),
        out,
        err,
        stdin,
    )
}

/// Builds a run's client from its loaded configuration.
type ClientFromConfig = Box<dyn FnOnce(&Config) -> profilarr_core::Result<ProfilarrClient>>;

/// Where a run's client comes from.
pub(crate) enum Connect {
    /// Load configuration, then build the client from it.
    Config(ClientFromConfig),
    /// Use this client and load no configuration.
    Client(ProfilarrClient),
}

impl Connect {
    /// Load configuration and connect where it says.
    pub(crate) fn config() -> Self {
        Self::Config(Box::new(ProfilarrClient::from_config))
    }
}

/// Where a run reads configuration, which client it uses, and how it builds
/// the runtime for commands that call the API.
pub(crate) struct Session<'e, E, F> {
    env: &'e E,
    connect: Connect,
    runtime: F,
}

impl<'e, E: Env, F: FnOnce() -> io::Result<Runtime>> Session<'e, E, F> {
    pub(crate) const fn new(env: &'e E, connect: Connect, runtime: F) -> Self {
        Self {
            env,
            connect,
            runtime,
        }
    }
}

fn current_thread() -> io::Result<Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

pub(crate) fn run_inner<I, T, E, F>(
    argv: I,
    session: Session<'_, E, F>,
    out: &mut impl Output,
    err: &mut impl Output,
    stdin: &mut impl Input,
) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    E: Env,
    F: FnOnce() -> io::Result<Runtime>,
{
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(error) => return usage(&error, session.env, out, err),
    };
    let look = Look::resolve(out.is_terminal(), out.terminal_width(), session.env);
    let format = cli.globals.output;
    match execute(cli, session, err, stdin) {
        Ok(outcome) => outcome::emit(&outcome, format, look, out, err),
        Err(error) => outcome::report(err, &error),
    }
}

/// Writes help, a version or a usage error where clap would and returns
/// clap's exit code.
fn usage(
    error: &clap::Error,
    env: &impl Env,
    out: &mut impl Output,
    err: &mut impl Output,
) -> ExitCode {
    let code = ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2));
    let written = if error.use_stderr() {
        write_styled(err, error, env)
    } else {
        write_styled(out, error, env)
    };
    // As with clap's own exit, a message that cannot be written changes
    // nothing about the exit code.
    if let Err(_unwritable) = written {}
    code
}

fn write_styled(stream: &mut impl Output, error: &clap::Error, env: &impl Env) -> io::Result<()> {
    let rendered = error.render();
    let text = if colour(stream.is_terminal(), env) {
        rendered.ansi().to_string()
    } else {
        rendered.to_string()
    };
    stream.write_all(text.as_bytes())?;
    stream.flush()
}

/// Checks the command, confirms it when destructive, then runs it.
///
/// The checks and the confirmation come first, so a command that cannot or
/// may not run fails before any config is loaded, client built or request
/// sent. Only commands that call the API build a runtime.
fn execute<E, F>(
    cli: Cli,
    session: Session<'_, E, F>,
    err: &mut impl Output,
    stdin: &mut impl Input,
) -> Result<Outcome, CliError>
where
    E: Env,
    F: FnOnce() -> io::Result<Runtime>,
{
    let Cli {
        command: parsed,
        globals,
    } = cli;
    let invocation = match parsed {
        Command::Local(Local::Completions { shell }) => {
            return Ok(Outcome::bytes(completions::run(shell, command())));
        }
        Command::Local(Local::Man { out_dir }) => {
            man::run(command(), &out_dir).map_err(|error| {
                CliError::runtime(format!(
                    "could not write man pages to {}: {error}",
                    out_dir.display()
                ))
            })?;
            return Ok(Outcome::empty());
        }
        Command::Operation(invocation) => invocation,
    };
    invocation.check()?;
    confirm(&*invocation, globals.yes, stdin, err)?;
    let Session {
        env,
        connect,
        runtime,
    } = session;
    let (client, configured) = match connect {
        Connect::Client(client) => (client, None),
        Connect::Config(build) => {
            let config = globals.connection.config(env)?;
            (build(&config)?, config.log.level)
        }
    };
    let level = logging::level(globals.verbosity, configured.as_deref(), err);
    let runtime = runtime()?;
    let outcome = logging::run_logged(&runtime, invocation.run(&client), level, env, err);
    // Dropping the runtime would wait for a name lookup that outlived its
    // timeout before the outcome is written.
    runtime.shutdown_background();
    outcome
}
