//! The rmcp [`ServerHandler`] for [`AppTools`].

use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult,
    PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{MaybeSendFuture, RequestContext};
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};

use super::arguments::shortened;
use super::budget::enforce_response_budget;
use super::confirm::{confirmation_channel, elicit_legacy};
use super::error::tool_error;
use super::handler::AppTools;
use super::pipeline::Admitted;

impl ServerHandler for AppTools {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::default();
        // Named explicitly rather than via `ProtocolVersion::LATEST`
        // so an SDK upgrade cannot silently change the advertised version.
        info.protocol_version = ProtocolVersion::V_2026_07_28;
        info.capabilities = ServerCapabilities::builder().enable_tools().build();
        info.server_info = Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
            .with_description(env!("CARGO_PKG_DESCRIPTION"));
        info.instructions = Some(include_str!("instructions.md").to_string());
        info
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, McpError>> + MaybeSendFuture + '_ {
        let tools = if self.0.read_only {
            &self.0.read_only_tools
        } else {
            &self.0.all_tools
        };
        std::future::ready(Ok(ListToolsResult::with_all_items(tools.to_vec())
            .with_ttl_ms(300_000)
            .with_cache_scope(CacheScope::Private)))
    }

    /// Every failure of a known tool is a tool error the agent can read and
    /// act on. Only an unknown tool name, or a request rmcp cannot decode, such
    /// as one whose arguments are not an object, is a protocol error.
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let Some(entry) = self.0.entries.get(request.name.as_ref()) else {
            // Quoted, so a line break in the name cannot pass for a log line.
            tracing::info!(tool = ?shortened(&request.name), "call_tool: tool not found");
            return Err(McpError::invalid_params("tool not found", None));
        };
        tracing::info!(tool = %request.name, "call_tool");
        Ok(
            match self.admit(entry, request, confirmation_channel(&context)) {
                Ok(Admitted::Run(call)) => {
                    enforce_response_budget(call.await, self.0.max_response_bytes).into()
                }
                Ok(Admitted::ConfirmMrtr(input_required)) => input_required.into(),
                Ok(Admitted::ConfirmLegacy { prompt, call }) => {
                    match elicit_legacy(&context, prompt).await {
                        Ok(()) => {
                            enforce_response_budget(call.await, self.0.max_response_bytes).into()
                        }
                        Err(message) => tool_error(message).into(),
                    }
                }
                Err(message) => tool_error(message).into(),
            },
        )
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.0
            .entries
            .get(name)
            .filter(|entry| !self.0.read_only || entry.read_only)
            .map(|entry| entry.tool.clone())
    }
}
