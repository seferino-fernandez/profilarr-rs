//! The [`Operation`] trait and the [`Visitor`] that walks every operation.

use std::future::Future;

use profilarr_core::ProfilarrClient;
use serde::Serialize;

use crate::Spec;

/// One Profilarr operation the adapters expose: a zero-sized type whose
/// [`Spec`] is its single declaration.
pub trait Operation: Sized + 'static {
    /// The operation's typed input.
    type Params: Send + 'static;
    /// What a successful call returns.
    type Output: Serialize + Send;
    /// The operation's names, policy, view and adapter faces.
    const SPEC: Spec;

    /// Rejects parameters that cannot work, before the adapter loads
    /// configuration, asks for a confirmation or sends a request.
    ///
    /// # Errors
    ///
    /// Returns [`profilarr_core::Error::InvalidInput`] naming the parameter.
    fn check(_params: &Self::Params) -> profilarr_core::Result<()> {
        Ok(())
    }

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
