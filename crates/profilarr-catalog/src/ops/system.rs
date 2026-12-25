//! System health, aggregate status and the served OpenAPI document.

use profilarr_core::models::{HealthCheckResponse, StatusResponse};
use profilarr_core::{Error, ProfilarrClient};
use serde_json::value::RawValue;

use super::NoParams;
use crate::macros::{cli_shows, mcp_tools, spec};
use crate::{Column, Operation, Spec, View};

/// Shows public server health.
///
/// Profilarr serves health without authentication, so this runs on a
/// client without an API key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Health;

impl Operation for Health {
    type Params = NoParams;
    type Output = HealthCheckResponse;
    const SPEC: Spec = spec! {
        name: "get_health",
        title: "Get Profilarr health",
        about: "Show public server health.",
        long_about: "Show public server health. Needs no API key; a configured key is still sent.",
        policy: READ,
        view: View::Table(&[
            Column::new("/status", "Status"),
            Column::new("/timestamp", "Timestamp"),
        ]),
        cli: ("system", "health", shortcut: "health"),
        mcp: (
            "profilarr_get_health",
            "Get Profilarr's current public health state (healthy, degraded, or unhealthy) and server timestamp",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.system().health().await
    }
}

/// Shows server status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Status;

impl Operation for Status {
    type Params = NoParams;
    type Output = StatusResponse;
    const SPEC: Spec = spec! {
        name: "get_status",
        title: "Get Profilarr status",
        about: "Show server status.",
        policy: READ,
        view: View::Table(&[
            Column::new("/version", "Version"),
            Column::new("/uptime", "Uptime Seconds"),
            Column::new("/timezone", "Timezone"),
            Column::new("/jobs/active", "Active Jobs"),
            Column::new("/jobs/queued", "Queued Jobs"),
            Column::new("/announcements/unread", "Unread"),
        ]),
        cli: ("system", "status", shortcut: "status"),
        mcp: (
            "profilarr_get_status",
            "Get aggregate Profilarr version, database, Arr, job, backup, and announcement status",
        ),
    };

    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        client.system().status().await
    }
}

/// Prints Profilarr's served OpenAPI document.
///
/// The output is the document's JSON text, checked but not decoded, so the MCP
/// summary decodes only the parts it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Openapi;

/// The route the OpenAPI document is served from.
const OPENAPI_ROUTE: &str = "/api/v1/openapi.json";

impl Operation for Openapi {
    type Params = NoParams;
    type Output = Box<RawValue>;
    const SPEC: Spec = spec! {
        name: "get_openapi",
        title: "Get OpenAPI document",
        about: "Print Profilarr's served OpenAPI document.",
        long_about: "Print Profilarr's served OpenAPI document: whole with `--output json`, as a list of its operations in the other formats. The MCP tool returns a summary of it instead of the whole document.",
        policy: READ,
        view: View::Document,
        cli: ("system", "openapi"),
        mcp: (
            "profilarr_get_openapi_summary",
            "Summarize Profilarr's served OpenAPI document; CLI users can run `profilarr --output json system openapi` for the full document",
            title: "Get OpenAPI summary",
        ),
    };

    /// # Errors
    ///
    /// Returns [`Error::Deserialization`] when the served document is not
    /// JSON.
    async fn call(
        client: &ProfilarrClient,
        NoParams {}: NoParams,
    ) -> profilarr_core::Result<Self::Output> {
        let body = client.system().openapi().await?;
        serde_json::from_slice(&body).map_err(|source| Error::Deserialization {
            endpoint: OPENAPI_ROUTE,
            source,
        })
    }
}

mcp_tools!(Health; gets: Status => crate::mcp::VerboseArgs);

#[cfg(feature = "mcp")]
impl crate::mcp::McpOperation for Openapi {
    type Args = NoParams;
    type Shape = ();
    type Result = crate::mcp::OpenApiSummary;

    fn params(args: NoParams) -> (NoParams, ()) {
        crate::mcp::unshaped(args)
    }

    /// # Errors
    ///
    /// Returns [`Error::Deserialization`] when the document has no
    /// `info.title`, `info.version` or `paths` object.
    fn result(output: Box<RawValue>, (): ()) -> profilarr_core::Result<Self::Result> {
        crate::mcp::OpenApiSummary::from_document(&output).map_err(|source| {
            Error::Deserialization {
                endpoint: OPENAPI_ROUTE,
                source,
            }
        })
    }
}

cli_shows!(Status, Openapi);

#[cfg(feature = "cli")]
impl crate::cli::CliOperation for Health {
    type Args = NoParams;

    fn params(args: &NoParams) -> NoParams {
        *args
    }

    fn report(
        _args: &NoParams,
        output: &HealthCheckResponse,
    ) -> profilarr_core::Result<crate::cli::Report> {
        Ok(
            if output.status == profilarr_core::models::HealthStatus::Unhealthy {
                crate::cli::Report::Failed("Profilarr reports status unhealthy")
            } else {
                crate::cli::Report::Show
            },
        )
    }
}
