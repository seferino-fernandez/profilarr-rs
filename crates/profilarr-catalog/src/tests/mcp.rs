//! The MCP walk of the catalogue: exactly the operations with an MCP face.

use profilarr_core::testing::{Canned, InMemory};
use profilarr_core::{Error, Method, ProfilarrClient, SecretString};
use serde_json::json;

use crate::mcp::McpOperation;
use crate::ops::{NoParams, system};
use crate::{Operation, Visitor, visit};

#[test]
fn the_mcp_walk_visits_exactly_the_operations_with_an_mcp_face() {
    #[derive(Default)]
    struct Walk {
        faces: Vec<&'static str>,
        tools: Vec<&'static str>,
    }
    impl Visitor for Walk {
        fn operation<O: Operation>(&mut self) {
            if let Some(face) = O::SPEC.adapters.mcp() {
                self.faces.push(face.name);
            }
        }
        fn mcp<O: McpOperation>(&mut self) {
            self.tools
                .extend(O::SPEC.adapters.mcp().map(|face| face.name));
        }
    }
    let mut walk = Walk::default();
    visit(&mut walk);
    assert_eq!(walk.tools, walk.faces);
    assert_eq!(walk.tools.len(), 18);
}

fn client(upstream: &InMemory) -> ProfilarrClient {
    ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .transport(upstream.clone())
        .build()
        .unwrap()
}

#[tokio::test]
async fn a_list_tool_wraps_its_items_with_their_count() {
    let upstream = InMemory::new();
    upstream.respond(Method::GET, "/api/v1/arr", Canned::json(&json!([])));

    let result =
        crate::ops::arr::List::handle_tool(&client(&upstream), crate::mcp::VerboseArgs::default())
            .await
            .unwrap();

    assert_eq!(
        serde_json::to_value(result).unwrap(),
        json!({"items": [], "count": 0})
    );
}

#[tokio::test]
async fn the_openapi_tool_returns_a_summary_and_rejects_a_document_without_info() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/openapi.json",
        Canned::json(&json!({
            "info": {"title": "Profilarr", "version": "2.0.0"},
            "paths": {"/api/v1/health": {"get": {}}}
        })),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/openapi.json",
        Canned::json(&json!({"paths": {}})),
    );
    let client = client(&upstream);

    let summary = system::Openapi::handle_tool(&client, NoParams {})
        .await
        .unwrap();
    let failure = system::Openapi::handle_tool(&client, NoParams {})
        .await
        .unwrap_err();

    assert_eq!(
        serde_json::to_value(summary).unwrap(),
        json!({
            "title": "Profilarr",
            "version": "2.0.0",
            "path_count": 1,
            "operations": ["GET /api/v1/health"]
        })
    );
    assert!(
        matches!(
            failure,
            Error::Deserialization {
                endpoint: "/api/v1/openapi.json",
                ..
            }
        ),
        "{failure:?}"
    );
}
