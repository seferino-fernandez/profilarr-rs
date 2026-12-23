//! Calls MCP tools in process: every call goes over an [`McpConnection`],
//! the path a real request takes, against a client answered by
//! [`InMemory`].

use profilarr_core::testing::{Canned, InMemory, StatusCode};
use profilarr_core::{ProfilarrClient, SecretString};
use profilarr_mcp::{AppTools, McpConfig};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ErrorData as McpError, JsonObject,
    Tool,
};
use serde_json::{Value, json};

use super::connection::{HANDSHAKE, McpConnection};

/// The API key every test client sends.
pub(crate) const API_KEY: &str = "test-key";

/// A client answered by `upstream`.
pub(crate) fn client(upstream: &InMemory) -> ProfilarrClient {
    ProfilarrClient::builder()
        .api_key(SecretString::from(API_KEY))
        .transport(upstream.clone())
        .build()
        .unwrap()
}

/// Tools with the default MCP settings, answered by `upstream`.
pub(crate) fn tools_for(upstream: &InMemory) -> AppTools {
    tools_with(upstream, &McpConfig::default())
}

/// Tools with the MCP settings `mcp`, answered by `upstream`.
pub(crate) fn tools_with(upstream: &InMemory, mcp: &McpConfig) -> AppTools {
    AppTools::new(client(upstream), mcp)
}

/// Read-only tools answered by `upstream`.
pub(crate) fn read_only_tools(upstream: &InMemory) -> AppTools {
    tools_with(
        upstream,
        &McpConfig {
            read_only: true,
            ..McpConfig::default()
        },
    )
}

/// What the calling client can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Client {
    /// Speaks an older protocol, so it cannot answer a confirmation.
    Legacy,
    /// Speaks protocol 2026-07-28 and can elicit a form.
    Eliciting,
}

/// The client capabilities that declare form elicitation.
pub(crate) fn eliciting_capabilities() -> Value {
    json!({"elicitation": {"form": {}}})
}

/// A connection to `tools` ready for requests from `client`: a legacy
/// client has run the `initialize` handshake.
pub(crate) async fn connect(tools: &AppTools, client: Client) -> McpConnection {
    let mut connection = McpConnection::open(tools.clone());
    if client == Client::Legacy {
        let response = connection.initialize(HANDSHAKE, json!({})).await;
        assert_eq!(
            response["result"]["protocolVersion"], HANDSHAKE,
            "{response}"
        );
    }
    connection
}

/// `arguments` as the object a tool call carries.
pub(crate) fn arguments(arguments: Value) -> JsonObject {
    let Value::Object(arguments) = arguments else {
        panic!("tool arguments are an object: {arguments}");
    };
    arguments
}

/// A call of tool `name` with `arguments`.
pub(crate) fn request(name: &str, arguments: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name.to_string()).with_arguments(self::arguments(arguments))
}

/// Sends `request` as `client` on `connection`.
pub(crate) async fn call_on(
    connection: &mut McpConnection,
    client: Client,
    request: &CallToolRequestParams,
) -> Result<CallToolResponse, McpError> {
    let params = serde_json::to_value(request).unwrap();
    let response = match client {
        Client::Legacy => connection.request("tools/call", params).await,
        Client::Eliciting => {
            connection
                .stateless("tools/call", params, eliciting_capabilities())
                .await
        }
    };
    response_of(&response)
}

/// The tool response or protocol error a `tools/call` response carries.
pub(crate) fn response_of(response: &Value) -> Result<CallToolResponse, McpError> {
    if let Some(error) = response.get("error") {
        return Err(decode(error));
    }
    let result = response.get("result").unwrap_or(&Value::Null);
    Ok(if result["resultType"] == "input_required" {
        CallToolResponse::InputRequired(decode(result))
    } else {
        CallToolResponse::Complete(decode(result))
    })
}

/// `value` decoded as `T`, which the server's message must be.
fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{error}: {value}"))
}

/// Sends `request` as `client` on a fresh connection to `tools`.
pub(crate) async fn call_as(
    tools: &AppTools,
    client: Client,
    request: CallToolRequestParams,
) -> Result<CallToolResponse, McpError> {
    call_on(&mut connect(tools, client).await, client, &request).await
}

/// Calls tool `name` as a [`Client::Legacy`] client.
pub(crate) async fn call(
    tools: &AppTools,
    name: &str,
    arguments: Value,
) -> Result<CallToolResponse, McpError> {
    call_as(tools, Client::Legacy, request(name, arguments)).await
}

/// Calls tool `name` and returns its complete result.
pub(crate) async fn call_tool(tools: &AppTools, name: &str, arguments: Value) -> CallToolResult {
    complete(call(tools, name, arguments).await)
}

/// The result a call completed with, panicking on a protocol error or a
/// response that is not complete.
pub(crate) fn complete(response: Result<CallToolResponse, McpError>) -> CallToolResult {
    let response = response.unwrap();
    let CallToolResponse::Complete(result) = response else {
        panic!("expected a complete response, got {response:?}");
    };
    result
}

/// The structured content of a successful tool result.
pub(crate) fn structured(result: CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "tool call failed: {result:?}");
    result.structured_content.unwrap()
}

/// The one text block of a failed tool result.
pub(crate) fn error_text(result: &CallToolResult) -> &str {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    assert_eq!(result.structured_content, None, "{result:?}");
    assert_eq!(result.content.len(), 1, "{result:?}");
    &result.content[0].as_text().unwrap().text
}

/// The tools `tools/list` advertises to a legacy client of `tools`.
pub(crate) async fn listed(tools: &AppTools) -> Vec<Tool> {
    let mut connection = connect(tools, Client::Legacy).await;
    let response = connection.request("tools/list", json!({})).await;
    serde_json::from_value(response["result"]["tools"].clone())
        .unwrap_or_else(|error| panic!("{error}: {response}"))
}

/// An answer with HTTP `status` and the JSON `body`.
pub(crate) fn canned(status: u16, body: &Value) -> Canned {
    Canned::status(StatusCode::from_u16(status).unwrap()).with_json(body)
}

/// `METHOD route` of every request `upstream` received.
pub(crate) fn sent(upstream: &InMemory) -> Vec<String> {
    upstream
        .requests()
        .into_iter()
        .map(|request| format!("{} {}", request.method, request.route))
        .collect()
}

/// Reads the response fixture `<name>.json` that `profilarr-core` keeps for
/// every operation.
pub(crate) fn fixture(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../profilarr-core/tests/fixtures/v1")
        .join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The name of every tool the catalogue exposes over MCP.
pub(crate) fn catalogue_tools() -> std::collections::BTreeSet<&'static str> {
    use profilarr_catalog::mcp::McpOperation;
    use profilarr_catalog::{Visitor, visit};

    struct Names(std::collections::BTreeSet<&'static str>);
    impl Visitor for Names {
        fn mcp<O: McpOperation>(&mut self) {
            if let Some(face) = O::SPEC.adapters.mcp() {
                self.0.insert(face.name);
            }
        }
    }
    let mut names = Names(std::collections::BTreeSet::new());
    visit(&mut names);
    names.0
}
