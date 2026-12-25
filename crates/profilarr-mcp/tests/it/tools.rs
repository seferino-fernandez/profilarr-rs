//! What each tool sends and returns, end to end through the call pipeline.

use profilarr_core::Method;
use profilarr_core::testing::{Canned, InMemory, RecordedBody, StatusCode};
use profilarr_mcp::{ConfirmDestructive, McpConfig};
use serde_json::{Value, json};

use crate::common::{
    call_tool, canned, error_text, fixture, sent, structured, tools_for, tools_with,
};

fn create_arguments() -> Value {
    json!({
        "name": "Private DB",
        "repository_url": "https://example.test/private.git",
        "personal_access_token": "test-pat",
        "git_user_name": "Operator",
        "git_user_email": "operator@example.test"
    })
}

#[tokio::test]
async fn every_list_tool_returns_its_items_with_their_count() {
    for (tool, route, name) in [
        (
            "profilarr_list_arr_instances",
            "/api/v1/arr",
            "list_arr_instances",
        ),
        (
            "profilarr_list_databases",
            "/api/v1/databases",
            "list_databases",
        ),
        ("profilarr_list_backups", "/api/v1/backups", "list_backups"),
        (
            "profilarr_list_announcements",
            "/api/v1/announcements",
            "list_announcements",
        ),
    ] {
        for fixture_name in [format!("{name}.empty"), name.to_string()] {
            let upstream = InMemory::new();
            let items = fixture(&fixture_name);
            upstream.respond(Method::GET, route, canned(200, &items));

            let content = structured(call_tool(&tools_for(&upstream), tool, json!({})).await);

            let object = content.as_object().unwrap();
            assert_eq!(
                object.keys().map(String::as_str).collect::<Vec<_>>(),
                ["items", "count"],
                "{tool}"
            );
            assert_eq!(content["count"], json!(items.as_array().unwrap().len()));
            assert_eq!(
                content["count"],
                json!(content["items"].as_array().unwrap().len())
            );
        }
    }
}

#[tokio::test]
async fn database_wire_flags_come_back_as_booleans() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/databases",
        canned(200, &fixture("list_databases")),
    );

    let content = structured(
        call_tool(
            &tools_for(&upstream),
            "profilarr_list_databases",
            json!({"verbose": true}),
        )
        .await,
    );

    let item = &content["items"][0];
    assert_eq!(item["auto_pull"], json!(true));
    assert_eq!(item["enabled"], json!(true));
    assert_eq!(item["is_private"], json!(false));
    assert_eq!(item["local_ops_enabled"], json!(false));
}

#[tokio::test]
async fn database_create_sends_core_defaults_and_an_allowed_explicit_strategy() {
    for strategy in [None, Some("align")] {
        let upstream = InMemory::new();
        upstream.respond(
            Method::POST,
            "/api/v1/databases",
            canned(201, &fixture("create_database")),
        );
        let mut arguments = create_arguments();
        let mut expected = arguments.clone();
        expected["sync_strategy"] = json!(0);
        expected["auto_pull"] = json!(false);
        expected["local_ops_enabled"] = json!(strategy.is_some());
        if let Some(strategy) = strategy {
            arguments["local_ops_enabled"] = json!(true);
            arguments["conflict_strategy"] = json!(strategy);
            expected["conflict_strategy"] = json!(strategy);
        }

        let content = structured(
            call_tool(
                &tools_for(&upstream),
                "profilarr_create_database",
                arguments,
            )
            .await,
        );

        assert_eq!(content["id"], 7);
        assert_eq!(upstream.requests()[0].body, RecordedBody::Json(expected));
    }
}

#[tokio::test]
async fn database_create_rejects_a_token_with_an_explicit_strategy_before_any_request() {
    let upstream = InMemory::new();
    let mut arguments = create_arguments();
    arguments["conflict_strategy"] = json!("override");

    let result = call_tool(
        &tools_for(&upstream),
        "profilarr_create_database",
        arguments,
    )
    .await;

    let text = error_text(&result);
    assert!(text.contains("conflict_strategy"), "{text}");
    assert!(text.contains("requires local_ops_enabled"), "{text}");
    assert!(!text.contains("test-pat"), "{text}");
    assert_eq!(sent(&upstream), Vec::<String>::new());
}

#[tokio::test]
async fn an_undecodable_create_answer_says_how_to_check_before_retrying() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::POST,
        "/api/v1/databases",
        Canned::status(StatusCode::CREATED).with_body("not a database test-pat"),
    );

    let result = call_tool(
        &tools_for(&upstream),
        "profilarr_create_database",
        create_arguments(),
    )
    .await;

    assert_eq!(
        error_text(&result),
        "failed to decode response from /api/v1/databases: expected ident at line 1 column 2; \
         the request may have reached Profilarr; check with profilarr_list_databases \
         before retrying"
    );
}

#[tokio::test]
async fn a_write_without_a_usable_answer_names_the_tool_to_check_with() {
    let mcp = McpConfig {
        confirm_destructive: ConfirmDestructive::Off,
        ..McpConfig::default()
    };
    for (tool, arguments, method, route, check) in [
        (
            "profilarr_create_database",
            create_arguments(),
            Method::POST,
            "/api/v1/databases",
            Some("check with profilarr_list_databases"),
        ),
        (
            "profilarr_update_database",
            json!({"id": 7, "name": "Main"}),
            Method::PATCH,
            "/api/v1/databases/{id}",
            Some("check with profilarr_get_database"),
        ),
        (
            "profilarr_delete_database",
            json!({"id": 7}),
            Method::DELETE,
            "/api/v1/databases/{id}",
            Some("check with profilarr_list_databases"),
        ),
        (
            "profilarr_sync_database",
            json!({"id": 7}),
            Method::POST,
            "/api/v1/databases/{id}/sync",
            Some("check last_synced_at with profilarr_get_database"),
        ),
        (
            "profilarr_create_backup",
            json!({}),
            Method::POST,
            "/api/v1/backups",
            Some("check with profilarr_list_backups"),
        ),
        (
            "profilarr_delete_backup",
            json!({"filename": "backup-1.tar.gz"}),
            Method::DELETE,
            "/api/v1/backups/{filename}",
            Some("check with profilarr_list_backups"),
        ),
        (
            "profilarr_update_backup_settings",
            json!({"retention_days": 7}),
            Method::PATCH,
            "/api/v1/backups/settings",
            Some("check with profilarr_get_backup_settings"),
        ),
        (
            "profilarr_get_announcement",
            json!({"id": "first"}),
            Method::GET,
            "/api/v1/announcements/{id}",
            None,
        ),
    ] {
        let upstream = InMemory::new();
        upstream.respond(method, route, Canned::status(StatusCode::BAD_GATEWAY));

        let result = call_tool(&tools_with(&upstream, &mcp), tool, arguments).await;

        let hint = check.map_or_else(String::new, |check| {
            format!("; the request may have reached Profilarr; {check} before retrying")
        });
        assert_eq!(
            error_text(&result),
            format!("Profilarr rejected the request (HTTP 502){hint}"),
            "{tool}"
        );
    }
}

#[tokio::test]
async fn an_id_only_database_update_is_rejected_before_any_request() {
    let upstream = InMemory::new();

    let result = call_tool(
        &tools_for(&upstream),
        "profilarr_update_database",
        json!({"id": 7}),
    )
    .await;

    assert!(
        error_text(&result).contains("at least one field must be provided"),
        "{result:?}"
    );
    assert_eq!(sent(&upstream), Vec::<String>::new());
}

#[tokio::test]
async fn an_unhealthy_server_is_a_successful_health_result() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        canned(503, &fixture("get_health.unhealthy")),
    );

    let content =
        structured(call_tool(&tools_for(&upstream), "profilarr_get_health", json!({})).await);

    assert_eq!(content["status"], "unhealthy");
    assert_eq!(content["timestamp"], "2026-07-21T12:00:00Z");
}

#[tokio::test]
async fn a_setup_redirect_is_a_tool_error() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::status(StatusCode::SEE_OTHER).with_header("Location", "/auth/setup"),
    );

    let result = call_tool(&tools_for(&upstream), "profilarr_get_health", json!({})).await;

    assert_eq!(
        error_text(&result),
        "Profilarr has not finished first-run setup (redirected to /auth/setup)"
    );
}

#[tokio::test]
async fn an_openapi_summary_of_a_non_json_document_is_a_tool_error() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/openapi.json",
        Canned::status(StatusCode::OK).with_body("<html>sentinel</html>"),
    );

    let result = call_tool(
        &tools_for(&upstream),
        "profilarr_get_openapi_summary",
        json!({}),
    )
    .await;

    assert_eq!(
        error_text(&result),
        "failed to decode response from /api/v1/openapi.json: expected value at line 1 column 1"
    );
}

#[tokio::test]
async fn an_openapi_summary_lists_the_served_operations() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/openapi.json",
        canned(200, &fixture("get_open_api_spec")),
    );

    let content = structured(
        call_tool(
            &tools_for(&upstream),
            "profilarr_get_openapi_summary",
            json!({}),
        )
        .await,
    );

    assert_eq!(content["operations"], json!(["GET /api/v1/status"]));
}

#[tokio::test]
async fn an_expired_key_is_reported_as_expired() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/status",
        canned(401, &json!({"error": "API key has expired"})),
    );

    let result = call_tool(&tools_for(&upstream), "profilarr_get_status", json!({})).await;

    assert!(error_text(&result).contains("expired"), "{result:?}");
}

#[tokio::test]
async fn a_result_over_the_budget_becomes_a_response_too_large_error() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/backups",
        canned(200, &fixture("list_backups")),
    );
    let tools = tools_with(
        &upstream,
        &McpConfig {
            max_response_bytes: 300,
            ..McpConfig::default()
        },
    );

    let result = call_tool(&tools, "profilarr_list_backups", json!({})).await;

    let body: Value = serde_json::from_str(error_text(&result)).unwrap();
    assert_eq!(body["error"], "response_too_large");
    assert_eq!(body["limit"], 300);
}
