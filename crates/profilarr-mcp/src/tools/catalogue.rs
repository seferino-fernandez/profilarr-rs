//! The MCP adapter over the operation catalogue: every tool, its schemas and
//! its handler come from [`profilarr_catalog::visit`], built once into a
//! per-tool entry table.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use profilarr_catalog::mcp::McpOperation;
use profilarr_catalog::{Visitor, visit};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::Value;

use super::arguments::decode;
use super::error::{error_text, tool_error};
use super::handler::AppTools;
use super::schema::{close_object_map, input_schema, output_schema};

/// A tool call whose arguments are decoded, ready to run.
pub(super) type ToolFuture<'a> = Pin<Box<dyn Future<Output = CallToolResult> + Send + 'a>>;

/// Decodes a tool's arguments into the call that runs it, or the
/// `invalid_arguments` message of arguments that do not decode.
pub(super) type Prepare = for<'a> fn(&'a AppTools, Value) -> Result<ToolFuture<'a>, String>;

/// One tool: its advertised definition and the facts every call checks.
pub(super) struct ToolEntry {
    /// The tool as advertised, its schemas closed.
    pub(super) tool: Tool,
    /// The argument names its input schema declares.
    pub(super) declared_keys: Box<[Box<str>]>,
    /// Whether its policy is destructive, so the caller confirms it.
    pub(super) needs_confirm: bool,
    /// Whether its policy only reads.
    pub(super) read_only: bool,
    /// Decodes its arguments and builds the call.
    pub(super) prepare: Prepare,
}

/// One entry for every catalogue operation the MCP server exposes, in
/// catalogue order.
pub(super) fn entries() -> Vec<ToolEntry> {
    struct Entries(Vec<ToolEntry>);
    impl Visitor for Entries {
        fn mcp<O: McpOperation>(&mut self) {
            self.0.push(entry::<O>(tool::<O>()));
        }
    }
    let mut entries = Entries(Vec::new());
    visit(&mut entries);
    entries.0
}

fn entry<O: McpOperation>(mut tool: Tool) -> ToolEntry {
    close_object_map(Arc::make_mut(&mut tool.input_schema));
    if let Some(output) = tool.output_schema.as_mut() {
        close_object_map(Arc::make_mut(output));
    }
    let declared_keys = tool
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|properties| properties.keys().map(|key| key.as_str().into()))
        .collect();
    ToolEntry {
        tool,
        declared_keys,
        needs_confirm: O::SPEC.policy.destructive == Some(true),
        read_only: O::SPEC.policy.read_only,
        prepare: prepare::<O>,
    }
}

/// Decodes the arguments of operation `O` and builds the call that runs it.
fn prepare<O: McpOperation>(tools: &AppTools, arguments: Value) -> Result<ToolFuture<'_>, String> {
    let args = decode::<O::Args>(arguments)?;
    Ok(Box::pin(async move {
        match O::handle_tool(&tools.client, args).await {
            Ok(result) => serde_json::to_value(result).map_or_else(
                |_error| tool_error("failed to serialize the tool result"),
                CallToolResult::structured,
            ),
            Err(error) => tool_error(error_text(&error)),
        }
    }))
}

/// The tool an operation's MCP face and policy describe.
fn tool<O: McpOperation>() -> Tool {
    let spec = O::SPEC;
    let (name, title, description) = spec
        .adapters
        .mcp()
        .map_or((spec.name, spec.title, spec.about), |face| {
            (face.name, face.title, face.description)
        });
    let policy = spec.policy;
    Tool::new_with_raw(name, Some(description.into()), input_schema::<O::Args>())
        .with_title(title)
        .with_raw_output_schema(output_schema::<O::Result>())
        .with_annotations(ToolAnnotations::from_raw(
            Some(title.into()),
            Some(policy.read_only),
            policy.destructive,
            Some(policy.idempotent),
            Some(policy.open_world),
        ))
}
