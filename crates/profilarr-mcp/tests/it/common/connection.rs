//! The client end of an MCP connection served over an in-memory pipe, the
//! way the stdio transport serves standard input and output.

use profilarr_mcp::AppTools;
use rmcp::ServiceExt;
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf,
};

/// The protocol version whose requests carry their own lifecycle metadata.
pub(crate) const STATELESS: &str = "2026-07-28";

/// An older protocol version, negotiated with an `initialize` handshake.
pub(crate) const HANDSHAKE: &str = "2025-11-25";

/// The first protocol version that added server-initiated form elicitation.
pub(crate) const HANDSHAKE_2025_06_18: &str = "2025-06-18";

/// A protocol version predating elicitation support.
pub(crate) const HANDSHAKE_2025_03_26: &str = "2025-03-26";

/// One newline-delimited JSON-RPC connection to an [`AppTools`] server.
pub(crate) struct McpConnection {
    writer: WriteHalf<DuplexStream>,
    lines: Lines<BufReader<ReadHalf<DuplexStream>>>,
    next_id: u64,
}

impl McpConnection {
    /// Serves `tools` on a fresh pipe and returns its client end. The server
    /// task ends when the connection is dropped.
    pub(crate) fn open(tools: AppTools) -> Self {
        let (client, server) = tokio::io::duplex(1024 * 1024);
        tokio::spawn(async move {
            // A failed handshake reaches the test as a JSON-RPC error or a
            // closed pipe, so the error itself is not needed here.
            if let Ok(running) = tools.serve(server).await {
                drop(running.waiting().await);
            }
        });
        let (reader, writer) = tokio::io::split(client);
        Self {
            writer,
            lines: BufReader::new(reader).lines(),
            next_id: 1,
        }
    }

    /// Runs the `initialize` handshake at `version` with the client
    /// `capabilities`, then sends `notifications/initialized`. Returns the
    /// `initialize` response.
    pub(crate) async fn initialize(&mut self, version: &str, capabilities: Value) -> Value {
        let response = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": version,
                    "capabilities": capabilities,
                    "clientInfo": {"name": "harness", "version": "0"}
                }),
            )
            .await;
        self.notify(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
        response
    }

    /// Sends one JSON-RPC message without waiting for a reply.
    pub(crate) async fn notify(&mut self, message: Value) {
        let mut line = message.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes()).await.unwrap();
    }

    /// Sends the request `method` with `params` without waiting for its
    /// response, and returns its id.
    pub(crate) async fn start(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        self.notify(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        id
    }

    /// The next message the server sends.
    pub(crate) async fn next(&mut self) -> Value {
        let line = self
            .lines
            .next_line()
            .await
            .unwrap()
            .unwrap_or_else(|| panic!("the server closed the pipe before answering"));
        serde_json::from_str(&line).unwrap()
    }

    /// Sends the request `method` with `params` and returns the response
    /// carrying its id, skipping any notification sent first.
    pub(crate) async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.start(method, params).await;
        self.response_to(id).await
    }

    /// The response to the request `id`, skipping any message sent first.
    pub(crate) async fn response_to(&mut self, id: u64) -> Value {
        loop {
            let message = self.next().await;
            if message["id"] == json!(id) {
                return message;
            }
        }
    }

    /// Sends `method` with `params` and answers any server-initiated
    /// `elicitation/create` requests using `reply`, returning the final
    /// response and every elicitation parameter object the server sent.
    pub(crate) async fn request_with_elicitation(
        &mut self,
        method: &str,
        params: Value,
        mut reply: impl FnMut(&Value) -> Value,
    ) -> (Value, Vec<Value>) {
        let id = self.start(method, params).await;
        let mut elicitations = Vec::new();
        loop {
            let message = self.next().await;
            if message.get("method").and_then(Value::as_str) == Some("elicitation/create") {
                let server_id = message["id"].clone();
                let elicit_params = message["params"].clone();
                let response_body = reply(&elicit_params);
                elicitations.push(elicit_params);
                let mut envelope = response_body;
                envelope["jsonrpc"] = json!("2.0");
                envelope["id"] = server_id;
                self.notify(envelope).await;
                continue;
            }
            if message["id"] == json!(id) {
                return (message, elicitations);
            }
        }
    }

    /// Sends a stateless request at [`STATELESS`]: its protocol version and
    /// the client `capabilities` ride in `_meta` instead of a handshake.
    pub(crate) async fn stateless(
        &mut self,
        method: &str,
        mut params: Value,
        capabilities: Value,
    ) -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": STATELESS,
            "io.modelcontextprotocol/clientInfo": {"name": "harness", "version": "0"},
            "io.modelcontextprotocol/clientCapabilities": capabilities
        });
        self.request(method, params).await
    }
}
