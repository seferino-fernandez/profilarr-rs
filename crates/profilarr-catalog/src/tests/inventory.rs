//! The operation inventory: every operation's CLI path, MCP tool and policy.

use std::collections::BTreeSet;

use super::specs::specs;
use crate::{Adapters, Policy};

/// `(CLI group, CLI leaf, MCP tool, policy)` for every operation, in
/// catalogue order.
const INVENTORY: &[(&str, &str, Option<&str>, Policy)] = &[
    (
        "system",
        "health",
        Some("profilarr_get_health"),
        Policy::READ,
    ),
    (
        "system",
        "status",
        Some("profilarr_get_status"),
        Policy::READ,
    ),
    (
        "system",
        "openapi",
        Some("profilarr_get_openapi_summary"),
        Policy::READ,
    ),
    (
        "arr-instances",
        "list",
        Some("profilarr_list_arr_instances"),
        Policy::READ,
    ),
    (
        "databases",
        "list",
        Some("profilarr_list_databases"),
        Policy::READ,
    ),
    (
        "databases",
        "get",
        Some("profilarr_get_database"),
        Policy::READ,
    ),
    (
        "databases",
        "create",
        Some("profilarr_create_database"),
        Policy::EXTERNAL_CREATE,
    ),
    (
        "databases",
        "update",
        Some("profilarr_update_database"),
        Policy::CLOSED_UPDATE,
    ),
    (
        "databases",
        "delete",
        Some("profilarr_delete_database"),
        Policy::DELETE,
    ),
    (
        "databases",
        "sync",
        Some("profilarr_sync_database"),
        Policy::EXTERNAL_ACTION,
    ),
    ("jobs", "get", Some("profilarr_get_job"), Policy::READ),
    ("jobs", "wait", None, Policy::READ),
    (
        "backups",
        "list",
        Some("profilarr_list_backups"),
        Policy::READ,
    ),
    (
        "backups",
        "create",
        Some("profilarr_create_backup"),
        Policy::CLOSED_CREATE,
    ),
    ("backups", "download", None, Policy::READ),
    ("backups", "upload", None, Policy::CLOSED_CREATE),
    (
        "backups",
        "delete",
        Some("profilarr_delete_backup"),
        Policy::DELETE,
    ),
    (
        "settings",
        "get",
        Some("profilarr_get_backup_settings"),
        Policy::READ,
    ),
    (
        "settings",
        "update",
        Some("profilarr_update_backup_settings"),
        Policy::DESTRUCTIVE_UPDATE,
    ),
    (
        "announcements",
        "list",
        Some("profilarr_list_announcements"),
        Policy::READ,
    ),
    (
        "announcements",
        "get",
        Some("profilarr_get_announcement"),
        Policy::CLOSED_UPDATE,
    ),
];

#[test]
fn every_operation_has_its_cli_path_mcp_tool_and_policy() {
    let actual = specs()
        .iter()
        .map(|spec| {
            let cli = spec.adapters.cli();
            (
                cli.group,
                cli.name,
                spec.adapters.mcp().map(|mcp| mcp.name),
                spec.policy,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(actual, INVENTORY);
}

#[test]
fn only_health_and_status_have_shortcuts_named_after_their_leaf() {
    let shortcuts = specs()
        .iter()
        .filter_map(|spec| {
            let cli = spec.adapters.cli();
            cli.shortcut
                .map(|shortcut| (cli.group, cli.name, shortcut.name, shortcut.about))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        shortcuts,
        [
            ("system", "health", "health", "Show public server health."),
            ("system", "status", "status", "Show server status."),
        ]
    );
}

#[test]
fn destructive_mcp_tools_are_exactly_the_deletes_and_the_settings_update() {
    let destructive = specs()
        .iter()
        .filter(|spec| spec.policy.destructive == Some(true))
        .filter_map(|spec| spec.adapters.mcp().map(|mcp| mcp.name))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        destructive,
        BTreeSet::from([
            "profilarr_delete_backup",
            "profilarr_delete_database",
            "profilarr_update_backup_settings",
        ])
    );
}

#[test]
fn only_database_create_and_sync_reach_outside_profilarr() {
    let open_world = specs()
        .iter()
        .filter(|spec| spec.policy.open_world)
        .map(|spec| (spec.adapters.cli().group, spec.adapters.cli().name))
        .collect::<Vec<_>>();
    assert_eq!(open_world, [("databases", "create"), ("databases", "sync")]);
}

#[test]
fn mcp_tools_carry_the_operation_title_unless_they_return_a_summary() {
    for spec in specs() {
        if let Some(mcp) = spec.adapters.mcp() {
            let expected = match mcp.name {
                "profilarr_get_openapi_summary" => "Get OpenAPI summary",
                _ => spec.title,
            };
            assert_eq!(mcp.title, expected, "{}", mcp.name);
            assert!(!mcp.description.trim().is_empty(), "{}", mcp.name);
        }
    }
}

#[test]
fn cli_only_operations_say_why() {
    for spec in specs() {
        if let Adapters::CliOnly { reason, .. } = spec.adapters {
            assert!(!reason.trim().is_empty(), "{}", spec.name);
        }
    }
}

#[test]
fn no_operation_uses_the_config_group() {
    assert!(
        specs()
            .iter()
            .all(|spec| spec.adapters.cli().group != "config")
    );
}
