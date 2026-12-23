//! Serves the MCP server over stdio.

use rmcp::ServiceExt;

use crate::tools::AppTools;

/// Serves `tools` over stdio until the client disconnects.
pub(crate) async fn serve(tools: AppTools) -> anyhow::Result<()> {
    let service = tools.serve(rmcp::transport::io::stdio()).await?;
    service.waiting().await?;
    Ok(())
}
