//! [`AppTools`]: the rmcp tool handler. Owns the API client and the per-tool
//! entry table every call is checked against, built once per handler.

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::Arc;

use profilarr_core::ProfilarrClient;
use rmcp::model::Tool;

use super::catalogue::{ToolEntry, entries};
use super::confirm::Confirmations;
use crate::config::{ConfirmDestructive, McpConfig};

/// MCP tool handler for the Profilarr API.
///
/// A cheap handle: cloning it bumps one reference count, so every clone
/// shares the client, the tool table and the spent confirmations.
#[derive(Clone)]
pub struct AppTools(Arc<Inner>);

/// The state every [`AppTools`] handle shares.
pub struct Inner {
    pub(super) client: ProfilarrClient,
    /// Every tool by name, its schemas already closed.
    pub(super) entries: HashMap<String, ToolEntry>,
    /// Every tool, in catalogue order, as `tools/list` advertises it.
    pub(super) all_tools: Arc<[Tool]>,
    /// The read-only tools, in catalogue order, as `tools/list` advertises
    /// them in read-only mode.
    pub(super) read_only_tools: Arc<[Tool]>,
    /// The most bytes a whole serialized tool result may take.
    pub(super) max_response_bytes: usize,
    /// When destructive tools ask the client for confirmation.
    pub(super) confirm_destructive: ConfirmDestructive,
    /// Seals confirmation requests and remembers the spent ones.
    pub(super) confirmations: Confirmations,
    /// Whether only read-only tools are listed and callable.
    pub(super) read_only: bool,
}

impl AppTools {
    /// Builds a handler around `client` with the MCP settings `mcp`,
    /// registering every catalogue tool with its schemas closed once.
    #[must_use]
    pub fn new(client: ProfilarrClient, mcp: &McpConfig) -> Self {
        let ordered = entries();
        let all_tools: Arc<[Tool]> = ordered.iter().map(|entry| entry.tool.clone()).collect();
        let read_only_tools = ordered
            .iter()
            .filter(|entry| entry.read_only)
            .map(|entry| entry.tool.clone())
            .collect();
        Self(Arc::new(Inner {
            client,
            entries: ordered
                .into_iter()
                .map(|entry| (entry.tool.name.to_string(), entry))
                .collect(),
            all_tools,
            read_only_tools,
            max_response_bytes: mcp.max_response_bytes,
            confirm_destructive: mcp.confirm_destructive,
            confirmations: Confirmations::new(),
            read_only: mcp.read_only,
        }))
    }
}

impl Deref for AppTools {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}
