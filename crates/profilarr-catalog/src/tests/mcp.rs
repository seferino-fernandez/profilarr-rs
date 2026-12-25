//! The MCP walk of the catalogue: exactly the operations with an MCP face.

use std::assert_matches;

use profilarr_core::testing::{Canned, InMemory};
use profilarr_core::{Error, Method};
use serde_json::{Value, json};

use super::operations::client;
use crate::mcp::McpOperation;
use crate::ops::{NoParams, announcements, system};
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
            if O::SPEC.adapters.mcp().is_some() {
                self.faces.push(O::SPEC.name);
            }
        }
        fn mcp<O: McpOperation>(&mut self) {
            self.tools.push(O::SPEC.name);
        }
    }
    let mut walk = Walk::default();
    visit(&mut walk);
    assert_eq!(walk.tools, walk.faces);
    assert_eq!(walk.tools.len(), 18);
}

#[test]
fn a_tool_that_is_not_safe_to_repeat_names_a_read_only_tool_to_check_with() {
    #[derive(Default)]
    struct Walk {
        read_only: Vec<&'static str>,
        checks: Vec<(&'static str, &'static str)>,
        unchecked: Vec<&'static str>,
    }
    impl Visitor for Walk {
        fn mcp<O: McpOperation>(&mut self) {
            let policy = O::SPEC.policy;
            if policy.read_only {
                self.read_only
                    .extend(O::SPEC.adapters.mcp().map(|face| face.name));
            }
            match O::RETRY_CHECK {
                Some(check) => self.checks.push((O::SPEC.name, check)),
                None if !policy.idempotent => self.unchecked.push(O::SPEC.name),
                None => {}
            }
        }
    }
    let mut walk = Walk::default();
    visit(&mut walk);
    assert_eq!(walk.unchecked, Vec::<&str>::new());
    for (name, check) in walk.checks {
        let named = check.split(' ').next_back().unwrap();
        assert!(walk.read_only.contains(&named), "{name}: {check}");
    }
}

#[tokio::test]
async fn a_list_tool_wraps_its_items_with_their_count() {
    let upstream = InMemory::new();
    let notice = |id: &str| {
        json!({
            "id": id,
            "title": "API migration",
            "severity": "warning",
            "publishedAt": "2026-07-21T12:00:00Z"
        })
    };
    upstream.respond(
        Method::GET,
        "/api/v1/announcements",
        Canned::json(&json!([notice("first"), notice("second")])),
    );

    let result = announcements::List::handle_tool(&client(&upstream), (NoParams {}, false))
        .await
        .unwrap();

    let result = serde_json::to_value(result).unwrap();
    assert_eq!(result["count"], 2);
    let ids = result["items"].as_array().unwrap().iter();
    let ids: Vec<&Value> = ids.map(|item| &item["id"]).collect();
    assert_eq!(ids, ["first", "second"]);
}

/// The OpenAPI tool's result when Profilarr serves `document`.
async fn openapi_summary(document: &Value) -> profilarr_core::Result<crate::mcp::OpenApiSummary> {
    let upstream = InMemory::new();
    upstream.respond(Method::GET, "/api/v1/openapi.json", Canned::json(document));
    system::Openapi::handle_tool(&client(&upstream), (NoParams {}, ())).await
}

#[tokio::test]
async fn the_openapi_tool_returns_a_summary() {
    let summary = openapi_summary(&json!({
        "info": {"title": "Profilarr", "version": "2.0.0"},
        "paths": {"/api/v1/health": {"get": {}}}
    }))
    .await
    .unwrap();

    assert_eq!(
        serde_json::to_value(summary).unwrap(),
        json!({
            "title": "Profilarr",
            "version": "2.0.0",
            "path_count": 1,
            "operations": ["GET /api/v1/health"]
        })
    );
}

#[tokio::test]
async fn the_openapi_tool_rejects_a_document_without_info() {
    assert_matches!(
        openapi_summary(&json!({"paths": {}})).await,
        Err(Error::Deserialization {
            endpoint: "/api/v1/openapi.json",
            ..
        })
    );
}
