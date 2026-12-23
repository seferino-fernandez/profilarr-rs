//! A failing tool's text: the public message, Profilarr's own message, and
//! nothing that could carry a secret or a URL.

use profilarr_core::Method;
use profilarr_core::testing::InMemory;
use profilarr_mcp::McpConfig;
use serde_json::{Value, json};

use crate::common::{call, call_tool, canned, complete, error_text, sent, tools_for, tools_with};

const SENTINEL: &str = "sentinel-secret-2f9c";

#[tokio::test]
async fn a_rejected_request_shows_the_upstream_message_but_no_secret_or_url() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::PATCH,
        "/api/v1/databases/{id}",
        canned(
            422,
            &json!({
                "message": "name must be unique",
                "token": SENTINEL,
                "detail": format!("see http://internal.example/x?apikey={SENTINEL}"),
                "url": "http://internal.example/api/v1/databases/7"
            }),
        ),
    );

    let result = call_tool(
        &tools_for(&upstream),
        "profilarr_update_database",
        json!({"id": 7, "name": "Main"}),
    )
    .await;

    let text = error_text(&result);
    assert!(
        text.starts_with("Profilarr rejected the request (HTTP 422)"),
        "{text}"
    );
    assert!(text.contains("name must be unique"), "{text}");
    assert!(!text.contains(SENTINEL), "{text}");
    assert!(!text.contains("http://"), "{text}");
    assert!(!text.contains("internal.example"), "{text}");
}

#[tokio::test]
async fn a_plain_api_404_has_no_next_step_hint() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases",
        canned(404, &json!({"error": "upstream unavailable"})),
    );

    let result = call_tool(&tools_for(&upstream), "profilarr_list_databases", json!({})).await;

    assert_eq!(
        error_text(&result),
        "Profilarr rejected the request (HTTP 404): upstream unavailable"
    );
}

#[tokio::test]
async fn a_forbidden_request_names_the_missing_permission_area() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        canned(
            403,
            &json!({"error": "API key does not have read access to Arr"}),
        ),
    );

    let result = call_tool(&tools_for(&upstream), "profilarr_get_status", json!({})).await;

    assert_eq!(
        error_text(&result),
        "permission denied (403): the API key does not have access to this permission area: \
         API key does not have read access to Arr"
    );
}

/// One tool of every family, the route it reads and its arguments.
const FAMILIES: [(&str, &str, &str); 6] = [
    ("profilarr_get_status", "/api/v1/status", "{}"),
    ("profilarr_list_arr_instances", "/api/v1/arr", "{}"),
    ("profilarr_list_databases", "/api/v1/databases", "{}"),
    ("profilarr_get_job", "/api/v1/jobs/{id}", r#"{"id": 7}"#),
    ("profilarr_list_backups", "/api/v1/backups", "{}"),
    (
        "profilarr_list_announcements",
        "/api/v1/announcements",
        "{}",
    ),
];

#[tokio::test]
async fn upstream_404_and_500_are_tool_errors_in_every_family() {
    for (tool, route, arguments) in FAMILIES {
        let arguments: Value = serde_json::from_str(arguments).unwrap();
        for (status, expected) in [
            (
                404,
                "Profilarr rejected the request (HTTP 404): upstream unavailable",
            ),
            (
                500,
                "Profilarr rejected the request (HTTP 500): upstream unavailable",
            ),
        ] {
            let expected = if tool == "profilarr_get_job" && status == 404 {
                "job 7 not found (404)"
            } else {
                expected
            };
            let upstream = InMemory::new();
            upstream.respond(
                Method::GET,
                route,
                canned(status, &json!({"error": "upstream unavailable"})),
            );
            let response = call(&tools_for(&upstream), tool, arguments.clone()).await;
            let result = complete(response);
            assert_eq!(error_text(&result), expected, "{tool}, HTTP {status}");
            assert_eq!(sent(&upstream), [format!("GET {route}")], "{tool}");
        }
    }
}

#[tokio::test]
async fn a_missing_resource_is_a_not_found_tool_error() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases/{id}",
        canned(404, &json!({"error": "Database not found"})),
    );

    let result = call_tool(
        &tools_for(&upstream),
        "profilarr_get_database",
        json!({"id": 7}),
    )
    .await;

    assert_eq!(error_text(&result), "database 7 not found (404)");
}

#[tokio::test]
async fn an_error_over_the_byte_budget_stays_an_error() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases",
        canned(422, &json!({"message": "x".repeat(4096)})),
    );
    let tools = tools_with(
        &upstream,
        &McpConfig {
            max_response_bytes: 300,
            ..McpConfig::default()
        },
    );

    let result = call_tool(&tools, "profilarr_list_databases", json!({})).await;

    let text = error_text(&result);
    assert!(text.contains("response_too_large"), "{text}");
    assert!(!text.contains("xxxx"), "{text}");
}
