//! The in-process MCP harness shared by the suite.

mod connection;
mod support;

pub(crate) use connection::{
    HANDSHAKE, HANDSHAKE_2025_03_26, HANDSHAKE_2025_06_18, McpConnection, STATELESS,
};
pub(crate) use support::{
    Client, call, call_as, call_tool, canned, catalogue_tools, complete, connect, error_text,
    fixture, listed, read_only_tools, request, response_of, sent, structured, tools_for,
    tools_with,
};
