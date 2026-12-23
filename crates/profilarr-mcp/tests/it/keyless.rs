//! A server started without an API key: health works, and every other tool
//! fails as a tool error without sending a request.

use profilarr_core::testing::InMemory;
use profilarr_core::{Error, Method, ProfilarrClient};
use profilarr_mcp::{AppTools, McpConfig};
use serde_json::json;

use crate::common::{call_tool, canned, catalogue_tools, error_text, fixture, sent, structured};

/// Tools over a client that has no API key, answered by `upstream`.
fn keyless_tools(upstream: &InMemory) -> AppTools {
    let client = ProfilarrClient::builder()
        .transport(upstream.clone())
        .build()
        .unwrap();
    AppTools::new(
        client,
        &McpConfig {
            confirm_destructive: profilarr_mcp::ConfirmDestructive::Off,
            ..McpConfig::default()
        },
    )
}

/// Arguments that decode for `tool`.
fn arguments(tool: &str) -> serde_json::Value {
    match tool {
        "profilarr_get_database"
        | "profilarr_delete_database"
        | "profilarr_sync_database"
        | "profilarr_get_job" => json!({"id": 7}),
        "profilarr_create_database" => {
            json!({"name": "Main", "repository_url": "https://example.test/db.git"})
        }
        "profilarr_update_database" => json!({"id": 7, "name": "Main"}),
        "profilarr_delete_backup" => json!({"filename": "backup-1.tar.gz"}),
        "profilarr_get_announcement" => json!({"id": "01K8000000000000000000000B"}),
        "profilarr_update_backup_settings" => json!({"retention_days": 7}),
        _ => json!({}),
    }
}

#[tokio::test]
async fn health_works_without_an_api_key() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        canned(200, &fixture("get_health")),
    );

    let result = call_tool(&keyless_tools(&upstream), "profilarr_get_health", json!({})).await;

    assert_eq!(structured(result)["status"], "healthy");
    assert_eq!(sent(&upstream), ["GET /api/v1/health"]);
}

#[tokio::test]
async fn every_other_tool_reports_the_missing_key_without_a_request() {
    let tools = catalogue_tools();
    assert!(tools.len() > 10, "{tools:?}");
    for tool in tools
        .into_iter()
        .filter(|tool| *tool != "profilarr_get_health")
    {
        let upstream = InMemory::new();
        let result = call_tool(&keyless_tools(&upstream), tool, arguments(tool)).await;
        assert_eq!(
            error_text(&result),
            Error::MissingApiKey.public_message(),
            "{tool}"
        );
        assert_eq!(sent(&upstream), [] as [String; 0], "{tool}");
    }
}
