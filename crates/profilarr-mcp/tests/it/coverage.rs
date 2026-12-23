//! Coverage the catalogue enforces: a body test for every tool, an
//! unknown-argument test for every tool, and the read-only and confirmation
//! settings against both kinds of client.

use std::collections::BTreeSet;

use profilarr_core::Method;
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use profilarr_mcp::{AppTools, ConfirmDestructive, McpConfig};
use rmcp::model::CallToolResponse;
use serde_json::{Value, json};

use crate::common::{
    Client, call_as, call_tool, catalogue_tools, complete, error_text, fixture, request, sent,
    structured, tools_with,
};

/// One body test: a tool, its arguments, the one request it must send and
/// the answer that request gets.
struct Body {
    tool: &'static str,
    arguments: Value,
    method: Method,
    route: &'static str,
    answer: Canned,
}

fn row(
    tool: &'static str,
    arguments: Value,
    method: Method,
    route: &'static str,
    answer: Canned,
) -> Body {
    Body {
        tool,
        arguments,
        method,
        route,
        answer,
    }
}

fn get(tool: &'static str, arguments: Value, route: &'static str, body: &str) -> Body {
    row(
        tool,
        arguments,
        Method::GET,
        route,
        Canned::json(&fixture(body)),
    )
}

/// Every tool's body test. A catalogue tool without a row fails
/// [`every_catalogue_tool_has_a_body_test`].
fn bodies() -> Vec<Body> {
    let mut bodies = reads();
    bodies.extend(writes());
    bodies
}

/// The body tests of the read-only tools.
fn reads() -> Vec<Body> {
    vec![
        get(
            "profilarr_get_health",
            json!({}),
            "/api/v1/health",
            "get_health",
        ),
        get(
            "profilarr_get_status",
            json!({}),
            "/api/v1/status",
            "get_status",
        ),
        get(
            "profilarr_get_openapi_summary",
            json!({}),
            "/api/v1/openapi.json",
            "get_open_api_spec",
        ),
        get(
            "profilarr_list_arr_instances",
            json!({}),
            "/api/v1/arr",
            "list_arr_instances",
        ),
        get(
            "profilarr_list_databases",
            json!({}),
            "/api/v1/databases",
            "list_databases",
        ),
        get(
            "profilarr_get_database",
            json!({"id": 7}),
            "/api/v1/databases/{id}",
            "get_database",
        ),
        get(
            "profilarr_get_job",
            json!({"id": 44}),
            "/api/v1/jobs/{id}",
            "get_job",
        ),
        get(
            "profilarr_list_backups",
            json!({}),
            "/api/v1/backups",
            "list_backups",
        ),
        get(
            "profilarr_get_backup_settings",
            json!({}),
            "/api/v1/backups/settings",
            "get_backup_settings",
        ),
        get(
            "profilarr_list_announcements",
            json!({}),
            "/api/v1/announcements",
            "list_announcements",
        ),
        get(
            "profilarr_get_announcement",
            json!({"id": "01K8000000000000000000000B"}),
            "/api/v1/announcements/{id}",
            "get_announcement",
        ),
    ]
}

/// The body tests of the tools that change Profilarr.
fn writes() -> Vec<Body> {
    let database = json!({"id": 7});
    vec![
        row(
            "profilarr_create_database",
            json!({"name": "Main", "repository_url": "https://example.test/db.git"}),
            Method::POST,
            "/api/v1/databases",
            Canned::json(&fixture("create_database")),
        ),
        row(
            "profilarr_update_database",
            json!({"id": 7, "name": "Main"}),
            Method::PATCH,
            "/api/v1/databases/{id}",
            Canned::json(&fixture("update_database")),
        ),
        row(
            "profilarr_delete_database",
            database.clone(),
            Method::DELETE,
            "/api/v1/databases/{id}",
            Canned::status(StatusCode::NO_CONTENT),
        ),
        row(
            "profilarr_sync_database",
            database,
            Method::POST,
            "/api/v1/databases/{id}/sync",
            Canned::json(&fixture("sync_database")),
        ),
        row(
            "profilarr_create_backup",
            json!({}),
            Method::POST,
            "/api/v1/backups",
            Canned::json(&fixture("create_backup")),
        ),
        row(
            "profilarr_delete_backup",
            json!({"filename": "backup-test.tar.gz"}),
            Method::DELETE,
            "/api/v1/backups/{filename}",
            Canned::json(&fixture("delete_backup")),
        ),
        row(
            "profilarr_update_backup_settings",
            json!({"retention_days": 7}),
            Method::PATCH,
            "/api/v1/backups/settings",
            Canned::json(&fixture("update_backup_settings")),
        ),
    ]
}

fn without_confirmation(upstream: &InMemory) -> AppTools {
    tools_with(
        upstream,
        &McpConfig {
            confirm_destructive: ConfirmDestructive::Off,
            ..McpConfig::default()
        },
    )
}

#[test]
fn every_catalogue_tool_has_a_body_test() {
    let rows: BTreeSet<&str> = bodies().iter().map(|body| body.tool).collect();
    assert_eq!(rows.len(), bodies().len(), "a tool has two rows");
    assert_eq!(rows, catalogue_tools());
}

#[tokio::test]
async fn every_tool_body_sends_its_one_request_and_succeeds() {
    for body in bodies() {
        let upstream = InMemory::new();
        upstream.respond(body.method.clone(), body.route, body.answer);

        let result = call_tool(
            &without_confirmation(&upstream),
            body.tool,
            body.arguments.clone(),
        )
        .await;

        let content = structured(result);
        assert!(content.is_object(), "{}: {content}", body.tool);
        assert_eq!(
            sent(&upstream),
            [format!("{} {}", body.method, body.route)],
            "{}",
            body.tool
        );
    }
}

/// Calls `tool` with an argument no tool declares, as a client that could
/// confirm, and checks it is refused before any request.
async fn rejects_an_unknown_argument(tool: &str) {
    let upstream = InMemory::new();
    let tools = tools_with(&upstream, &McpConfig::default());

    let result = complete(
        call_as(
            &tools,
            Client::Eliciting,
            request(tool, json!({"unexpected_key": true})),
        )
        .await,
    );

    let text = error_text(&result);
    assert!(
        text.starts_with("invalid_arguments: unknown argument \"unexpected_key\""),
        "{tool}: {text}"
    );
    assert_eq!(sent(&upstream), Vec::<String>::new(), "{tool}");
}

macro_rules! unknown_argument_tests {
    ($($test:ident => $tool:literal,)+) => {
        /// Every tool with its own unknown-argument test.
        const UNKNOWN_ARGUMENT_TESTED: &[&str] = &[$($tool),+];
        $(
            #[tokio::test]
            async fn $test() {
                rejects_an_unknown_argument($tool).await;
            }
        )+
    };
}

unknown_argument_tests! {
    get_health_rejects_an_unknown_argument => "profilarr_get_health",
    get_status_rejects_an_unknown_argument => "profilarr_get_status",
    get_openapi_summary_rejects_an_unknown_argument => "profilarr_get_openapi_summary",
    list_arr_instances_rejects_an_unknown_argument => "profilarr_list_arr_instances",
    list_databases_rejects_an_unknown_argument => "profilarr_list_databases",
    get_database_rejects_an_unknown_argument => "profilarr_get_database",
    create_database_rejects_an_unknown_argument => "profilarr_create_database",
    update_database_rejects_an_unknown_argument => "profilarr_update_database",
    delete_database_rejects_an_unknown_argument => "profilarr_delete_database",
    sync_database_rejects_an_unknown_argument => "profilarr_sync_database",
    get_job_rejects_an_unknown_argument => "profilarr_get_job",
    list_backups_rejects_an_unknown_argument => "profilarr_list_backups",
    create_backup_rejects_an_unknown_argument => "profilarr_create_backup",
    delete_backup_rejects_an_unknown_argument => "profilarr_delete_backup",
    get_backup_settings_rejects_an_unknown_argument => "profilarr_get_backup_settings",
    update_backup_settings_rejects_an_unknown_argument => "profilarr_update_backup_settings",
    list_announcements_rejects_an_unknown_argument => "profilarr_list_announcements",
    get_announcement_rejects_an_unknown_argument => "profilarr_get_announcement",
}

#[test]
fn every_catalogue_tool_has_an_unknown_argument_test() {
    let tested: BTreeSet<&str> = UNKNOWN_ARGUMENT_TESTED.iter().copied().collect();
    assert_eq!(tested.len(), UNKNOWN_ARGUMENT_TESTED.len());
    assert_eq!(tested, catalogue_tools());
}

/// What a destructive call does under one combination of settings.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Runs,
    Asks,
    RefusedReadOnly,
    RefusedUnconfirmable,
}

/// The outcome of deleting a database as `client`, with the settings
/// `read_only` and `confirm`, and whether a read tool still runs.
async fn outcome(read_only: bool, confirm: ConfirmDestructive, client: Client) -> Outcome {
    let upstream = InMemory::new();
    upstream.respond(
        Method::DELETE,
        "/api/v1/databases/{id}",
        Canned::status(StatusCode::NO_CONTENT),
    );
    upstream.respond(
        Method::GET,
        "/api/v1/health",
        Canned::json(&fixture("get_health")),
    );
    let tools = tools_with(
        &upstream,
        &McpConfig {
            read_only,
            confirm_destructive: confirm,
            ..McpConfig::default()
        },
    );

    let health =
        complete(call_as(&tools, client, request("profilarr_get_health", json!({}))).await);
    assert_eq!(structured(health)["status"], "healthy");
    let response = call_as(
        &tools,
        client,
        request("profilarr_delete_database", json!({"id": 7})),
    )
    .await
    .unwrap();
    let deleted = sent(&upstream).contains(&"DELETE /api/v1/databases/{id}".to_string());
    match response {
        CallToolResponse::InputRequired(_) => {
            assert!(!deleted);
            Outcome::Asks
        }
        CallToolResponse::Complete(result) if result.is_error == Some(true) => {
            assert!(!deleted);
            let text = error_text(&result);
            if text.starts_with("read_only: ") {
                Outcome::RefusedReadOnly
            } else {
                assert!(text.starts_with("confirmation_required: "), "{text}");
                Outcome::RefusedUnconfirmable
            }
        }
        CallToolResponse::Complete(result) => {
            assert_eq!(structured(result), json!({"id": 7, "deleted": true}));
            assert!(deleted);
            Outcome::Runs
        }
        other @ (CallToolResponse::Task(_) | _) => panic!("unexpected response {other:?}"),
    }
}

#[tokio::test]
async fn read_only_and_confirmation_settings_against_both_clients() {
    use ConfirmDestructive::{Auto, Off, Require};
    use Outcome::{Asks, RefusedReadOnly, RefusedUnconfirmable, Runs};

    for (read_only, confirm, client, expected) in [
        (false, Auto, Client::Eliciting, Asks),
        (false, Auto, Client::Legacy, Runs),
        (false, Require, Client::Eliciting, Asks),
        (false, Require, Client::Legacy, RefusedUnconfirmable),
        (false, Off, Client::Eliciting, Runs),
        (false, Off, Client::Legacy, Runs),
        (true, Auto, Client::Eliciting, RefusedReadOnly),
        (true, Auto, Client::Legacy, RefusedReadOnly),
        (true, Require, Client::Eliciting, RefusedReadOnly),
        (true, Require, Client::Legacy, RefusedReadOnly),
        (true, Off, Client::Eliciting, RefusedReadOnly),
        (true, Off, Client::Legacy, RefusedReadOnly),
    ] {
        assert_eq!(
            outcome(read_only, confirm, client).await,
            expected,
            "read_only={read_only} confirm={confirm:?} client={client:?}"
        );
    }
}
