//! An operation as an MCP tool: its JSON arguments and the shape of its
//! tool result.

use std::future::Future;

use profilarr_core::ProfilarrClient;
use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Operation;

/// An operation the `profilarr-mcp` server exposes as a tool.
pub trait McpOperation: Operation {
    /// The tool's JSON arguments: the operation's parameters, plus any
    /// argument that only shapes the result, such as `verbose`.
    type Args: DeserializeOwned + JsonSchema + Send + 'static;
    /// The result-shaping part of [`McpOperation::Args`].
    type Shape: Send;
    /// The structured tool result; always a JSON object.
    type Result: Serialize + JsonSchema + Send;

    /// How to find out whether the tool took effect after an error that leaves
    /// it open, such as `check with profilarr_list_databases`; none for a read
    /// and for a write with nothing to check.
    const RETRY_CHECK: Option<&'static str> = None;

    /// Splits the arguments into the operation's parameters and the shape
    /// of its result.
    fn params(args: Self::Args) -> (Self::Params, Self::Shape);

    /// Shapes the operation's output into the tool result.
    ///
    /// # Errors
    ///
    /// Returns [`profilarr_core::Error::Deserialization`] when the output
    /// lacks what the result needs.
    fn result(output: Self::Output, shape: Self::Shape) -> profilarr_core::Result<Self::Result>;

    /// Runs the tool on its split arguments and shapes its result.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Operation::call`] or [`McpOperation::result`].
    fn handle_tool(
        client: &ProfilarrClient,
        (params, shape): (Self::Params, Self::Shape),
    ) -> impl Future<Output = profilarr_core::Result<Self::Result>> + Send {
        async move {
            let output = Self::call(client, params).await?;
            Self::result(output, shape)
        }
    }
}

/// Tool arguments that are the operation's parameters as they are, with no
/// result shape.
pub(crate) fn unshaped<P>(params: P) -> (P, ()) {
    (params, ())
}
