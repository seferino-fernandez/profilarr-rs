//! Serves the MCP server over stdio.

use anyhow::Context as _;
use rmcp::ServiceExt;
use rmcp::service::{QuitReason, ServerInitializeError};

use crate::tools::AppTools;

/// Serves `tools` over stdio until the client disconnects.
pub(crate) async fn serve(tools: AppTools) -> anyhow::Result<()> {
    let service = match tools.serve(rmcp::transport::io::stdio()).await {
        Ok(service) => service,
        // The library's text quotes the message, which can carry a token.
        Err(ServerInitializeError::ExpectedInitializeRequest(_)) => {
            anyhow::bail!("the client's first message was not a request")
        }
        Err(error) => return Err(error.into()),
    };
    // Any other reason is the client leaving, which is how a session ends.
    if let QuitReason::JoinError(error) = service.waiting().await? {
        return Err(error).context("the server stopped unexpectedly");
    }
    Ok(())
}
