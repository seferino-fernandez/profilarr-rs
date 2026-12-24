//! Serves the MCP server over stdio.

use rmcp::ServiceExt;
use rmcp::service::ServerInitializeError;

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
    service.waiting().await?;
    Ok(())
}
