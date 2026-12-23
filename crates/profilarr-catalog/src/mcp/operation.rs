//! An operation as an MCP tool: its JSON arguments and the shape of its
//! tool result.

use std::future::Future;

use profilarr_core::ProfilarrClient;
use profilarr_core::redact::Redacted;
use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Failure, Operation};

/// An operation the `profilarr-mcp` server exposes as a tool.
pub trait McpOperation: Operation {
    /// The tool's JSON arguments: the operation's parameters, plus any
    /// argument that only shapes the result, such as `verbose`.
    type Args: DeserializeOwned + JsonSchema + Send + 'static;
    /// The result-shaping part of [`McpOperation::Args`].
    type Shape: Send;
    /// The structured tool result; always a JSON object.
    type Result: Serialize + JsonSchema + Send;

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

    /// Runs the tool and redacts its shaped result once, with the client's
    /// API key among the secrets masked.
    ///
    /// # Errors
    ///
    /// Returns [`Failure::Profilarr`] when the call or shaping fails and
    /// [`Failure::Serialize`] when the result cannot be serialized.
    fn handle_tool(
        client: &ProfilarrClient,
        args: Self::Args,
    ) -> impl Future<Output = Result<Redacted<Self::Result>, Failure>> + Send {
        let (params, shape) = Self::params(args);
        async move {
            let output = Self::call(client, params).await?;
            Ok(Redacted::with_client(
                &Self::result(output, shape)?,
                client,
            )?)
        }
    }
}

/// Tool arguments that are the operation's parameters as they are, with no
/// result shape.
pub(crate) fn unshaped<P>(params: P) -> (P, ()) {
    (params, ())
}
