//! The [`Operation`] trait, its [`Failure`], and the [`Visitor`] that walks
//! every operation.

use std::future::Future;

use profilarr_core::ProfilarrClient;
use profilarr_core::redact::Redacted;
use serde::Serialize;

use crate::Spec;

/// One Profilarr operation the adapters expose: a zero-sized type whose
/// [`Spec`] is its single declaration.
pub trait Operation: Sized + 'static {
    /// The operation's typed input.
    type Params: Send + 'static;
    /// What a successful call returns, before redaction.
    type Output: Serialize + Send;
    /// The operation's names, policy, view and adapter faces.
    const SPEC: Spec;

    /// Runs the operation against Profilarr.
    ///
    /// # Errors
    ///
    /// Returns the client's error, or [`profilarr_core::Error::InvalidInput`]
    /// for parameters rejected before any request.
    fn call(
        client: &ProfilarrClient,
        params: Self::Params,
    ) -> impl Future<Output = profilarr_core::Result<Self::Output>> + Send;

    /// Runs the operation and redacts its result once, with the client's
    /// API key among the secrets masked. Adapters only ever show this form.
    ///
    /// # Errors
    ///
    /// Returns [`Failure::Profilarr`] when the call fails and
    /// [`Failure::Serialize`] when the result cannot be serialized.
    fn handle(
        client: &ProfilarrClient,
        params: Self::Params,
    ) -> impl Future<Output = Result<Redacted<Self::Output>, Failure>> + Send {
        async move {
            let output = Self::call(client, params).await?;
            Ok(Redacted::with_client(&output, client)?)
        }
    }
}

/// Why an operation produced no output.
#[derive(Debug)]
pub enum Failure {
    /// The call failed.
    Profilarr(profilarr_core::Error),
    /// The result could not be serialized for redaction.
    Serialize(serde_json::Error),
}

impl From<profilarr_core::Error> for Failure {
    fn from(error: profilarr_core::Error) -> Self {
        Self::Profilarr(error)
    }
}

impl From<serde_json::Error> for Failure {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialize(error)
    }
}

/// Receives every operation of the catalogue, in [`visit`](fn@crate::visit)
/// order.
pub trait Visitor {
    /// Called once for each operation.
    fn operation<O: Operation>(&mut self) {}

    /// Called once for each operation, as the CLI command it is, after
    /// [`Visitor::operation`].
    #[cfg(feature = "cli")]
    fn cli<O: crate::cli::CliOperation>(&mut self) {}

    /// Called once for each operation the MCP server exposes, after
    /// [`Visitor::operation`] and `Visitor::cli`.
    #[cfg(feature = "mcp")]
    fn mcp<O: crate::mcp::McpOperation>(&mut self) {}
}
