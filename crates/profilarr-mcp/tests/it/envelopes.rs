//! The whole JSON-RPC response a client receives for a list result, a tool
//! error and a result over the byte budget.

use profilarr_core::Method;
use profilarr_core::testing::InMemory;
use profilarr_mcp::{AppTools, McpConfig};
use serde_json::{Value, json};

use crate::common::{Client, canned, connect, fixture, tools_for, tools_with};

/// The response to calling `name` with `arguments` as a legacy client.
async fn envelope(tools: &AppTools, name: &str, arguments: Value) -> Value {
    connect(tools, Client::Legacy)
        .await
        .request("tools/call", json!({"name": name, "arguments": arguments}))
        .await
}

fn backups() -> InMemory {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/backups",
        canned(200, &fixture("list_backups")),
    );
    upstream
}

#[tokio::test]
async fn a_list_result_envelope() {
    let response = envelope(&tools_for(&backups()), "profilarr_list_backups", json!({})).await;
    insta::assert_json_snapshot!("list_result", response);
}

#[tokio::test]
async fn a_tool_error_envelope() {
    let response = envelope(
        &tools_for(&InMemory::new()),
        "profilarr_get_database",
        json!({"id": 7}),
    )
    .await;
    insta::assert_json_snapshot!("tool_error", response);
}

#[tokio::test]
async fn an_oversized_result_envelope() {
    let tools = tools_with(
        &backups(),
        &McpConfig {
            max_response_bytes: 300,
            ..McpConfig::default()
        },
    );
    let response = envelope(&tools, "profilarr_list_backups", json!({})).await;
    insta::assert_json_snapshot!("oversized_result", response);
}
