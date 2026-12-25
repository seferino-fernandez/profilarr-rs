//! Asynchronous jobs.

use std::time::Duration;

use profilarr_core::models::{JobId, JobResponse};
use profilarr_core::{JobWaitOptions, ProfilarrClient};
use serde::Deserialize;

use crate::macros::{cli_shows, mcp_tools, spec};
use crate::{Column, Operation, Spec, View};

/// The columns a job shows.
const JOB: View = View::Table(&[
    Column::new("/id", "ID"),
    Column::new("/jobType", "Type"),
    Column::new("/status", "Status"),
    Column::new("/result/status", "Result"),
    Column::new("/source", "Source"),
    Column::new("/createdAt", "Created"),
    Column::new("/finishedAt", "Finished"),
]);

/// The job an operation targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct JobParams {
    /// Positive job identifier returned by a queued operation.
    pub id: JobId,
}

/// The job a get tool shows, and in how much detail.
#[cfg(feature = "mcp")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JobArgs {
    /// Positive job identifier returned by a queued operation.
    pub id: JobId,
    /// Return the full model instead of the compact view.
    #[serde(default)]
    pub verbose: bool,
}

#[cfg(feature = "mcp")]
impl crate::mcp::Verbose for JobArgs {
    type Params = JobParams;

    fn split(self) -> (JobParams, bool) {
        (JobParams { id: self.id }, self.verbose)
    }
}

/// Shows one job's queue state and latest completed run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Get;

impl Operation for Get {
    type Params = JobParams;
    type Output = JobResponse;
    const SPEC: Spec = spec! {
        name: "get_job",
        title: "Get Profilarr job",
        about: "Show one job's queue state and latest completed run.",
        policy: READ,
        view: JOB,
        cli: ("jobs", "get"),
        mcp: (
            "profilarr_get_job",
            "Get one Profilarr job's queue state and latest completed run. Poll it to follow a job ID that a queued operation returned; it is finished once its status is success, failed or cancelled. Pass verbose: true to see why it failed",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        params: JobParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.jobs().get(params.id).await
    }
}

/// The job to wait for, and how to poll it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
#[serde(deny_unknown_fields)]
pub struct WaitParams {
    /// Positive job identifier returned by a queued operation.
    pub id: JobId,
    /// Seconds between job-status requests (default: 2).
    #[cfg_attr(feature = "cli", arg(long, value_parser = clap::value_parser!(u64).range(1..)))]
    pub poll_interval: Option<u64>,
    /// Maximum seconds to wait for the job (default: 300).
    #[cfg_attr(feature = "cli", arg(long, value_parser = clap::value_parser!(u64).range(1..)))]
    pub timeout: Option<u64>,
}

impl WaitParams {
    /// The polling policy, with core's default for each unset value.
    pub(crate) fn options(self) -> profilarr_core::Result<JobWaitOptions> {
        let defaults = JobWaitOptions::default();
        JobWaitOptions::new(
            self.poll_interval
                .map_or(defaults.poll_interval(), Duration::from_secs),
            self.timeout.map_or(defaults.timeout(), Duration::from_secs),
        )
    }
}

/// Waits until one job succeeds or reaches a terminal failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wait;

impl Operation for Wait {
    type Params = WaitParams;
    type Output = JobResponse;
    const SPEC: Spec = spec! {
        name: "wait_job",
        title: "Wait for Profilarr job",
        about: "Wait until one job succeeds or reaches a terminal failure.",
        policy: READ,
        view: JOB,
        cli: ("jobs", "wait"),
        cli_only: "Waiting holds the call open for up to the timeout; MCP clients poll the job instead.",
    };

    async fn call(
        client: &ProfilarrClient,
        params: WaitParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.jobs().wait(params.id, params.options()?).await
    }
}

mcp_tools!(; gets: Get => JobArgs);

cli_shows!(Get);

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for Wait {
    type Args = WaitParams;
    const EXAMPLES: Option<&'static str> = Some(
        "Examples:\n  profilarr jobs wait 44\n  profilarr jobs wait 44 --poll-interval 5 --timeout 600",
    );

    fn params(args: &WaitParams) -> WaitParams {
        *args
    }
}
