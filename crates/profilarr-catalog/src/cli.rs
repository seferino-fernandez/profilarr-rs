//! The CLI face of an operation: its clap arguments, how they become the
//! operation's parameters, and how the CLI reports a successful run.

use std::time::Duration;

use profilarr_core::JobWaitOptions;
use profilarr_core::models::{DatabaseId, JobId};

use crate::Operation;

/// A top-level command group of the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// The plural kebab-case noun, such as `databases`.
    pub name: &'static str,
    /// The group's one-line help.
    pub about: &'static str,
}

/// Every command group, in help order. Each operation's
/// [`CliFace::group`](crate::CliFace::group) names one of them.
pub const GROUPS: &[Group] = &[
    Group {
        name: "system",
        about: "Inspect server health, status and the served OpenAPI document.",
    },
    Group {
        name: "arr-instances",
        about: "Inspect connected Radarr and Sonarr instances.",
    },
    Group {
        name: "databases",
        about: "Manage linked configuration databases.",
    },
    Group {
        name: "jobs",
        about: "Inspect and wait for asynchronous jobs.",
    },
    Group {
        name: "backups",
        about: "Create, transfer and delete backup archives.",
    },
    Group {
        name: "settings",
        about: "Show and update Profilarr's automatic-backup settings.",
    },
    Group {
        name: "announcements",
        about: "Read bulletin announcements.",
    },
];

/// An operation as a `profilarr` command.
pub trait CliOperation: Operation {
    /// The leaf command's arguments: the operation's parameters plus any
    /// flags only the CLI has.
    type Args: clap::Args + clap::FromArgMatches + Send + 'static;

    /// Usage examples shown at the end of the command's long help.
    const EXAMPLES: Option<&'static str> = None;

    /// A line added below an error after which the operation may still have
    /// taken effect.
    const MAY_HAVE_RUN: Option<&'static str> = None;

    /// Rejects arguments that cannot work, before any configuration is
    /// loaded or request sent.
    ///
    /// # Errors
    ///
    /// Returns [`profilarr_core::Error::InvalidInput`] naming the argument.
    fn check(_args: &Self::Args) -> profilarr_core::Result<()> {
        Ok(())
    }

    /// The operation's parameters.
    fn params(args: &Self::Args) -> Self::Params;

    /// How the CLI reports `output`.
    ///
    /// # Errors
    ///
    /// Returns [`profilarr_core::Error::InvalidInput`] for wait options that
    /// cannot be used.
    fn report(_args: &Self::Args, _output: &Self::Output) -> profilarr_core::Result<Report> {
        Ok(Report::Show)
    }
}

/// How the CLI reports a successful run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// The output itself, in the operation's view.
    Show,
    /// The output itself, then a failed check with this message.
    Failed(&'static str),
    /// A receipt naming what a finished write touched.
    Receipt(Touched),
    /// A receipt for the job a write queued, waited for when `wait` is set.
    Queued {
        /// The queued job.
        job_id: Option<JobId>,
        /// How to wait for the job, when asked to.
        wait: Option<JobWaitOptions>,
    },
}

/// What a finished write touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Touched {
    /// Linked databases.
    Databases(Vec<DatabaseId>),
    /// Backup archives, by file name.
    Backups(Vec<String>),
    /// A singleton without an ID, such as the backup settings.
    Singleton,
}

/// Optional waiting for a write that queues a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::Args)]
pub struct WaitFlags {
    /// Wait for the asynchronous job to finish.
    #[arg(long)]
    pub wait: bool,
    /// Seconds between job-status requests (default: 2; requires `--wait`).
    #[arg(long, requires = "wait", value_parser = clap::value_parser!(u64).range(1..))]
    pub poll_interval: Option<u64>,
    /// Maximum seconds to wait for the job (default: 300; requires `--wait`).
    #[arg(long, requires = "wait", value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout: Option<u64>,
}

impl WaitFlags {
    /// The polling policy when waiting was asked for, with core's default
    /// for each unset value.
    ///
    /// # Errors
    ///
    /// Returns [`profilarr_core::Error::InvalidInput`] for a zero interval
    /// or timeout.
    pub fn options(self) -> profilarr_core::Result<Option<JobWaitOptions>> {
        if !self.wait {
            return Ok(None);
        }
        let defaults = JobWaitOptions::default();
        JobWaitOptions::new(
            self.poll_interval
                .map_or(defaults.poll_interval(), Duration::from_secs),
            self.timeout.map_or(defaults.timeout(), Duration::from_secs),
        )
        .map(Some)
    }
}

/// The arguments of a write that queues a job: its parameters and
/// [`WaitFlags`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::Args)]
pub struct QueuedArgs<P: clap::Args> {
    /// The operation's parameters.
    #[command(flatten)]
    pub params: P,
    /// Whether and how to wait for the job.
    #[command(flatten)]
    pub wait: WaitFlags,
}
