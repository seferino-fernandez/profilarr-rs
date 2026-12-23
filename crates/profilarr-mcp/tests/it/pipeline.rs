//! The order of the checks every call passes: the read-only gate, then
//! undeclared keys, then decoding, then confirmation.

use profilarr_core::Method;
use profilarr_core::testing::InMemory;
use rmcp::ServerHandler;
use rmcp::model::{Tool, ToolAnnotations};
use serde_json::json;

use crate::common::{
    Client, call, call_as, call_tool, canned, complete, error_text, fixture, listed,
    read_only_tools, request, sent, structured, tools_for,
};

fn is_read_only(tool: &Tool) -> bool {
    tool.annotations
        .as_ref()
        .and_then(|annotations| annotations.read_only_hint)
        == Some(true)
}

fn is_destructive(tool: &Tool) -> bool {
    tool.annotations
        .as_ref()
        .and_then(|annotations: &ToolAnnotations| annotations.destructive_hint)
        == Some(true)
}

#[tokio::test]
async fn read_only_mode_refuses_every_write_tool_before_requests_arguments_and_confirmation() {
    let upstream = InMemory::new();
    let tools = read_only_tools(&upstream);
    let writes: Vec<Tool> = listed(&tools_for(&upstream))
        .await
        .into_iter()
        .filter(|tool| !is_read_only(tool))
        .collect();
    assert!(writes.len() >= 8, "{writes:?}");

    for tool in &writes {
        let result = complete(
            call_as(
                &tools,
                Client::Eliciting,
                request(&tool.name, json!({"id": 0, "unexpected_key": true})),
            )
            .await,
        );
        assert_eq!(
            error_text(&result),
            format!(
                "read_only: the server runs in read-only mode, and {} modifies Profilarr",
                tool.name
            )
        );
    }
    assert_eq!(sent(&upstream), Vec::<String>::new());
}

#[tokio::test]
async fn read_only_mode_lists_and_serves_only_read_tools() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        canned(200, &fixture("get_health")),
    );
    let full = tools_for(&upstream);
    let limited = read_only_tools(&upstream);

    let served = listed(&limited).await;
    let all = listed(&full).await;

    let expected: Vec<Tool> = all
        .iter()
        .filter(|tool| is_read_only(tool))
        .cloned()
        .collect();
    assert_eq!(served, expected);
    assert!(served.len() < all.len());
    for tool in &all {
        assert_eq!(
            limited.get_tool(&tool.name).is_some(),
            is_read_only(tool),
            "{}",
            tool.name
        );
    }
    let health = structured(call_tool(&limited, "profilarr_get_health", json!({})).await);
    assert_eq!(health["status"], "healthy");
}

#[tokio::test]
async fn an_unknown_tool_is_the_same_protocol_error_in_read_only_mode() {
    let upstream = InMemory::new();
    let refused = call(
        &read_only_tools(&upstream),
        "profilarr_no_such_tool",
        json!({}),
    )
    .await
    .unwrap_err();
    let original = call(&tools_for(&upstream), "profilarr_no_such_tool", json!({}))
        .await
        .unwrap_err();
    assert_eq!(refused, original);
}

#[tokio::test]
async fn every_tool_rejects_an_unknown_key_before_confirmation_or_any_request() {
    let upstream = InMemory::new();
    let tools = tools_for(&upstream);

    for tool in &listed(&tools).await {
        let result = complete(
            call_as(
                &tools,
                Client::Eliciting,
                request(&tool.name, json!({"unexpected_key": true})),
            )
            .await,
        );
        let text = error_text(&result);
        assert!(
            text.starts_with("invalid_arguments: unknown argument \"unexpected_key\""),
            "{}: {text}",
            tool.name
        );
    }
    assert_eq!(sent(&upstream), Vec::<String>::new());
}

#[tokio::test]
async fn a_malformed_parameter_is_rejected_before_confirmation_without_echoing_it() {
    let upstream = InMemory::new();
    let tools = tools_for(&upstream);
    let all = listed(&tools).await;
    let destructive: Vec<&Tool> = all.iter().filter(|tool| is_destructive(tool)).collect();
    assert_eq!(destructive.len(), 3, "{destructive:?}");

    for (name, arguments) in [
        ("profilarr_delete_database", json!({"id": 0})),
        ("profilarr_delete_database", json!({"id": "sentinel-value"})),
        (
            "profilarr_delete_backup",
            json!({"filename": "../sentinel-value"}),
        ),
        ("profilarr_delete_backup", json!({})),
        (
            "profilarr_update_backup_settings",
            json!({"schedule": "sentinel-value"}),
        ),
    ] {
        let result = complete(call_as(&tools, Client::Eliciting, request(name, arguments)).await);
        let text = error_text(&result);
        assert!(text.starts_with("invalid_arguments: "), "{name}: {text}");
        assert!(!text.contains("sentinel-value"), "{name}: {text}");
    }
    assert_eq!(sent(&upstream), Vec::<String>::new());
}
