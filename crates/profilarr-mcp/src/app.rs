//! Loads configuration, sets up logging and serves MCP over stdio.

use std::error::Error;
use std::fmt::Display;
use std::io::{stderr, stdout};
use std::process::ExitCode;

use anstream::{AutoStream, ColorChoice};
use clap::{CommandFactory, Parser};
use clap_complete::CompleteEnv;
use profilarr_core::ProfilarrClient;
use profilarr_core::env::{Env, SystemEnv, env_text};
use tracing::{Level, Metadata};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::{LevelFilter, filter_fn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::commands::{completions, man};
use crate::config::ServerConfig;
use crate::shared::{Args, Command};
use crate::stdio;
use crate::tools::AppTools;

/// The log level when neither `RUST_LOG`, `-v`/`-q` nor `[log] level` sets
/// a valid one.
const DEFAULT_LOG_LEVEL: LevelFilter = LevelFilter::INFO;

/// Returns the server's command-line definition, for shell completion and
/// documentation tools.
#[must_use]
pub fn command() -> clap::Command {
    Args::command()
}

/// Serves MCP over stdio, or emits completions or man pages when asked.
pub async fn run() -> ExitCode {
    // Dynamic completions: `COMPLETE=<shell> profilarr-mcp`. A no-op for normal runs; exits
    // the process when handling a completion request, so it must precede any stdout use.
    CompleteEnv::with_factory(Args::command).complete();

    let args = Args::parse();

    // Static completion scripts need no config, so emit and return early.
    if let Some(Command::Completions { shell }) = &args.command {
        return match completions::run(*shell, Args::command(), &mut stdout()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => failure(format_args!("cannot write to stdout: {error}")),
        };
    }

    // Man pages need no config, so emit and return early.
    if let Some(Command::Man { out_dir }) = &args.command {
        return match man::run(Args::command(), out_dir) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => failure(format_args!("{error:#}")),
        };
    }

    let config = match ServerConfig::load(args.overrides()) {
        Ok(config) => config,
        Err(error) => return failure(error.public_message()),
    };
    let client = match ProfilarrClient::from_config(&config.core) {
        Ok(client) => client,
        Err(error) => return failure(error.public_message()),
    };

    let flag = args
        .verbosity
        .is_present()
        .then(|| args.verbosity.tracing_level_filter());
    if let Err(error) = init_logging(flag, config.core.log.level.as_deref()) {
        return failure(format_args!("cannot install the log subscriber: {error}"));
    }

    tracing::info!(read_only = config.mcp.read_only, "profilarr-mcp starting");

    match stdio::serve(AppTools::new(client, &config.mcp)).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => failure(format_args!("{error:#}")),
    }
}

/// Logs to stderr at the level `RUST_LOG` > `-v`/`-q` > `[log] level` >
/// info, warning once when `RUST_LOG` or the configured level is not valid.
/// The colour rules are those of help and errors, which clap prints through
/// `anstream` too.
///
/// # Errors
///
/// Fails when the process already has a global log subscriber.
fn init_logging(
    flag: Option<LevelFilter>,
    configured: Option<&str>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let (env_filter, invalid_filter) = environment_filter(&SystemEnv);
    let (level, invalid_level) = match (&env_filter, flag) {
        (Some(_), _) => (DEFAULT_LOG_LEVEL, false),
        (None, Some(flag)) => (flag, false),
        (None, None) => configured.map_or((DEFAULT_LOG_LEVEL, false), configured_level),
    };
    tracing_subscriber::fmt()
        .with_writer(stderr)
        .with_ansi(AutoStream::choice(&stderr()) != ColorChoice::Never)
        .with_env_filter(env_filter.unwrap_or_else(|| {
            EnvFilter::new(format!(
                "profilarr_core={level},profilarr_mcp={level},rmcp={level}"
            ))
        }))
        .finish()
        .with(filter_fn(|metadata| !may_quote_messages(metadata)))
        .try_init()?;
    // Neither value is echoed: a mistyped secret could land in these settings.
    if invalid_filter {
        tracing::warn!(
            "{} is not a valid log filter and is ignored",
            EnvFilter::DEFAULT_ENV
        );
    }
    if invalid_level {
        tracing::warn!(
            "the configured log level (PROFILARR_LOG_LEVEL or [log] level) is not a valid level; \
             using {DEFAULT_LOG_LEVEL}"
        );
    }
    Ok(())
}

/// The filter `RUST_LOG` sets in `env`, none when it is unset or blank, and
/// whether it holds something else than a filter.
fn environment_filter(env: &impl Env) -> (Option<EnvFilter>, bool) {
    match env_text(env, EnvFilter::DEFAULT_ENV) {
        Ok(Some(directives)) if !directives.trim().is_empty() => {
            EnvFilter::try_new(directives).map_or((None, true), |filter| (Some(filter), false))
        }
        Ok(_) => (None, false),
        Err(_not_unicode) => (None, true),
    }
}

/// Whether an event is one of rmcp's debug or trace events. Some of them quote
/// whole MCP messages, which can carry a secret such as a personal access
/// token, so none is logged, not even when `RUST_LOG` asks for them.
fn may_quote_messages(metadata: &Metadata<'_>) -> bool {
    *metadata.level() > Level::INFO && metadata.target().starts_with("rmcp")
}

/// The configured level, or [`DEFAULT_LOG_LEVEL`] and `true` when it is not
/// a level.
fn configured_level(configured: &str) -> (LevelFilter, bool) {
    configured
        .trim()
        .parse()
        .map_or((DEFAULT_LOG_LEVEL, true), |level| (level, false))
}

/// Reports a failure before or instead of serving: one
/// `profilarr-mcp: <message>` line on stderr, then exit status 1.
#[expect(
    clippy::print_stderr,
    reason = "a startup failure can precede logging, so stderr is the only channel"
)]
fn failure(message: impl Display) -> ExitCode {
    eprintln!("profilarr-mcp: {message}");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::filter::LevelFilter;

    use super::{configured_level, init_logging};

    #[test]
    fn a_configured_level_is_read_trimmed_and_in_any_case() {
        assert_eq!(configured_level(" DEBUG "), (LevelFilter::DEBUG, false));
        assert_eq!(configured_level("warn"), (LevelFilter::WARN, false));
    }

    #[test]
    fn an_invalid_configured_level_falls_back_to_info_and_warns() {
        assert_eq!(configured_level("loud"), (LevelFilter::INFO, true));
    }

    #[test]
    fn a_log_subscriber_already_installed_is_an_error() {
        init_logging(None, None).expect("no subscriber is installed yet");

        init_logging(None, None).expect_err("a second subscriber cannot be installed");
    }
}
