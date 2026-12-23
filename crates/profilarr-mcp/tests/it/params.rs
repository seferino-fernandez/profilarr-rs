//! Identifier, name and range parameters are checked at runtime: an invalid
//! value is a tool error and reaches no endpoint.

use profilarr_core::testing::InMemory;
use serde_json::{Value, json};

use crate::common::{call_tool, error_text, sent, tools_with};
use profilarr_mcp::{ConfirmDestructive, McpConfig};

/// Every tool argument that names a resource or carries a bounded number,
/// with values it must refuse.
fn invalid_calls() -> Vec<(&'static str, Value)> {
    let mut calls = Vec::new();
    for tool in [
        "profilarr_get_database",
        "profilarr_delete_database",
        "profilarr_sync_database",
        "profilarr_get_job",
    ] {
        for id in [json!(0), json!(-1), json!("7"), json!(1.5)] {
            calls.push((tool, json!({"id": id})));
        }
    }
    for id in [json!(0), json!(-1)] {
        calls.push((
            "profilarr_update_database",
            json!({"id": id, "name": "Main"}),
        ));
    }
    for id in ["", "a/b", ".", ".."] {
        calls.push(("profilarr_get_announcement", json!({"id": id})));
    }
    for filename in [
        "",
        "backup-../../etc.tar.gz",
        "notes.tar.gz",
        "backup-a.zip",
        "backup-a/b.tar.gz",
    ] {
        calls.push(("profilarr_delete_backup", json!({"filename": filename})));
    }
    for sync_strategy in [-1, -60] {
        calls.push((
            "profilarr_update_database",
            json!({"id": 7, "sync_strategy": sync_strategy}),
        ));
        calls.push((
            "profilarr_create_database",
            json!({
                "name": "Main",
                "repository_url": "https://example.test/db.git",
                "sync_strategy": sync_strategy
            }),
        ));
    }
    for retention_days in [0, -1, 366] {
        calls.push((
            "profilarr_update_backup_settings",
            json!({"retention_days": retention_days}),
        ));
    }
    calls
}

#[tokio::test]
async fn every_invalid_identifier_name_or_range_is_a_tool_error_without_a_request() {
    let mcp = McpConfig {
        confirm_destructive: ConfirmDestructive::Off,
        ..McpConfig::default()
    };
    for (tool, arguments) in invalid_calls() {
        let upstream = InMemory::new();

        let result = call_tool(&tools_with(&upstream, &mcp), tool, arguments.clone()).await;

        let text = error_text(&result);
        assert!(!text.is_empty(), "{tool} {arguments}");
        assert_eq!(sent(&upstream), Vec::<String>::new(), "{tool} {arguments}");
    }
}

#[tokio::test]
async fn the_range_bounds_themselves_are_accepted() {
    let mcp = McpConfig {
        confirm_destructive: ConfirmDestructive::Off,
        ..McpConfig::default()
    };
    for (tool, arguments, route) in [
        (
            "profilarr_update_database",
            json!({"id": 7, "sync_strategy": 0}),
            "PATCH /api/v1/databases/{id}",
        ),
        (
            "profilarr_update_backup_settings",
            json!({"retention_days": 1}),
            "PATCH /api/v1/backups/settings",
        ),
        (
            "profilarr_update_backup_settings",
            json!({"retention_days": 365}),
            "PATCH /api/v1/backups/settings",
        ),
    ] {
        let upstream = InMemory::new();

        call_tool(&tools_with(&upstream, &mcp), tool, arguments.clone()).await;

        assert_eq!(sent(&upstream), [route], "{tool} {arguments}");
    }
}
