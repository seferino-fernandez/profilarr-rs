//! Chooses the log level and sends a run's log events to its error stream.

use std::future::Future;
use std::io::{self, Write};
use std::pin::pin;
use std::sync::{Arc, Mutex, PoisonError};

use clap_verbosity_flag::Verbosity;
use profilarr_core::env::{self, Env, env_text};
use tokio::runtime::Runtime;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::util::SubscriberInitExt;

use crate::Output;
use crate::output::colour;

/// The level when neither a flag nor configuration sets one.
const DEFAULT_LEVEL: LevelFilter = LevelFilter::ERROR;

/// The level: `-v`/`-q` when given, else the configured level, else
/// [`DEFAULT_LEVEL`]. A configured level that is not a level is reported once
/// on `err` and ignored.
pub(crate) fn level(
    verbosity: Verbosity,
    configured: Option<&str>,
    err: &mut impl Output,
) -> LevelFilter {
    if verbosity.is_present() {
        return verbosity.tracing_level_filter();
    }
    let Some(configured) = configured else {
        return DEFAULT_LEVEL;
    };
    configured.trim().parse().unwrap_or_else(|_invalid| {
        // The value is not echoed: a mistyped secret could land in this setting.
        let warned = writeln!(
            err,
            "profilarr: warning: {} or [log] level is not a valid log level; using {DEFAULT_LEVEL}",
            env::LOG_LEVEL
        );
        // The warning is advisory; a stderr that cannot take it changes nothing.
        if let Err(_unwritable) = warned {}
        DEFAULT_LEVEL
    })
}

/// The filter: `RUST_LOG` from `env` when it is set and valid, else `level` for
/// this program's crates. An invalid `RUST_LOG` is reported once on `err`.
fn filter(level: LevelFilter, env: &impl Env, err: &mut impl Output) -> EnvFilter {
    let chosen = || EnvFilter::new(format!("profilarr_core={level},profilarr_cli={level}"));
    let valid = match env_text(env, EnvFilter::DEFAULT_ENV) {
        Ok(Some(directives)) if !directives.trim().is_empty() => {
            EnvFilter::try_new(directives).ok()
        }
        Ok(_) => return chosen(),
        Err(_not_unicode) => None,
    };
    valid.unwrap_or_else(|| {
        // The value is not echoed: a mistyped secret could land here too.
        let warned = writeln!(
            err,
            "profilarr: warning: {} is not a valid log filter and is ignored",
            EnvFilter::DEFAULT_ENV
        );
        // The warning is advisory; a stderr that cannot take it changes nothing.
        if let Err(_unwritable) = warned {}
        chosen()
    })
}

/// Runs `future` on `runtime` with its log events written to `err` as they
/// happen, at `level` unless a valid `RUST_LOG` in `env` says otherwise.
pub(crate) fn run_logged<T>(
    runtime: &Runtime,
    future: impl Future<Output = T>,
    level: LevelFilter,
    env: &impl Env,
    err: &mut impl Output,
) -> T {
    let sink = Sink::default();
    let _scope = tracing_subscriber::fmt()
        .with_env_filter(filter(level, env, err))
        .with_ansi(colour(err.is_terminal(), env))
        .with_writer(sink.clone())
        .finish()
        .set_default();
    let mut future = pin!(future);
    let output = runtime.block_on(std::future::poll_fn(|context| {
        let poll = future.as_mut().poll(context);
        sink.drain_into(err);
        poll
    }));
    sink.drain_into(err);
    output
}

/// Log lines written since the last drain.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Sink {
    fn drain_into(&self, err: &mut impl Output) {
        let lines = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        if lines.is_empty() {
            return;
        }
        // Logs are the least important output; losing them fails nothing.
        if let Err(_unwritable) = err.write_all(&lines).and_then(|()| err.flush()) {}
    }
}

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Sink {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}
