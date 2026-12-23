//! The tool inventory a client sees: every tool `tools/list` advertises with
//! the CLI path of the same operation, in the default and read-only modes.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use profilarr_catalog::{Operation, Visitor, visit};
use profilarr_core::testing::InMemory;
use profilarr_mcp::AppTools;
use serde_json::Value;

use crate::common::{listed, read_only_tools, tools_for};

/// A hint as the inventory records it; an absent hint stays distinct from
/// `false`.
fn hint(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "true",
        Some(false) => "false",
        None => "absent",
    }
}

/// The sorted strings of a JSON array or the keys of a JSON object, or
/// `absent`.
fn names(value: Option<&Value>) -> String {
    let mut items: Vec<&str> = match value {
        Some(Value::Object(map)) => map.keys().map(String::as_str).collect(),
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
        Some(_) | None => return "absent".to_string(),
    };
    items.sort_unstable();
    format!("[{}]", items.join(", "))
}

/// The CLI path of each operation keyed by its MCP tool name, and the CLI
/// paths of the operations no tool serves.
fn cli_paths() -> (BTreeMap<&'static str, String>, Vec<String>) {
    #[derive(Default)]
    struct Paths(BTreeMap<&'static str, String>, Vec<String>);
    impl Visitor for Paths {
        fn operation<O: Operation>(&mut self) {
            let cli = O::SPEC.adapters.cli();
            let path = format!("{} {}", cli.group, cli.name);
            match O::SPEC.adapters.mcp() {
                Some(face) => {
                    self.0.insert(face.name, path);
                }
                None => self.1.push(path),
            }
        }
    }
    let mut paths = Paths::default();
    visit(&mut paths);
    (paths.0, paths.1)
}

/// One entry per advertised tool, then one per CLI-only operation.
async fn inventory(tools: &AppTools) -> String {
    let (paths, cli_only) = cli_paths();
    let mut entries = Vec::new();
    for tool in listed(tools).await {
        let annotations = tool.annotations.clone().unwrap_or_default();
        let mut entry = String::new();
        writeln!(entry, "tool: {}", tool.name).unwrap();
        writeln!(
            entry,
            "cli: {}",
            paths
                .get(tool.name.as_ref())
                .map_or("absent", String::as_str)
        )
        .unwrap();
        writeln!(
            entry,
            "title: {}",
            tool.title.as_deref().unwrap_or("absent")
        )
        .unwrap();
        writeln!(entry, "read_only: {}", hint(annotations.read_only_hint)).unwrap();
        writeln!(entry, "destructive: {}", hint(annotations.destructive_hint)).unwrap();
        writeln!(entry, "idempotent: {}", hint(annotations.idempotent_hint)).unwrap();
        writeln!(entry, "open_world: {}", hint(annotations.open_world_hint)).unwrap();
        writeln!(
            entry,
            "properties: {}",
            names(tool.input_schema.get("properties"))
        )
        .unwrap();
        writeln!(
            entry,
            "required: {}",
            names(tool.input_schema.get("required"))
        )
        .unwrap();
        entries.push(entry);
    }
    entries.sort();
    for cli in cli_only {
        entries.push(format!("tool: absent\ncli: {cli}\n"));
    }
    entries.join("\n")
}

#[tokio::test]
async fn tool_inventory_in_default_mode() {
    insta::assert_snapshot!(
        "tool_inventory_default",
        inventory(&tools_for(&InMemory::new())).await
    );
}

#[tokio::test]
async fn tool_inventory_in_read_only_mode() {
    insta::assert_snapshot!(
        "tool_inventory_read_only",
        inventory(&read_only_tools(&InMemory::new())).await
    );
}
