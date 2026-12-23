//! The advertised tool surface: names, annotations, closed schemas, promoted
//! headers, and server identity.

use std::collections::HashMap;

use profilarr_core::testing::InMemory;
use profilarr_mcp::AppTools;
use rmcp::model::Tool;
use serde_json::Value;

use crate::common::{listed, tools_for};

fn app_tools() -> AppTools {
    tools_for(&InMemory::new())
}

/// Every tool `tools/list` advertises in the default mode.
async fn all_tools() -> Vec<Tool> {
    listed(&app_tools()).await
}

/// The JSON pointers of every object schema node under `node` that lacks an
/// explicit `additionalProperties` or `required`: the nodes closing the
/// schema would still change. A node that only combines other schemas with
/// `anyOf`, `oneOf` or `allOf` and declares no properties is not an object
/// node itself.
fn unclosed_nodes(node: &Value, pointer: &str, unclosed: &mut Vec<String>) {
    match node {
        Value::Object(map) => {
            let combines = ["anyOf", "oneOf", "allOf"]
                .iter()
                .any(|key| map.contains_key(*key));
            let object = map.contains_key("properties")
                || (map.get("type") == Some(&Value::from("object")) && !combines);
            if object && !(map.contains_key("additionalProperties") && map.contains_key("required"))
            {
                unclosed.push(pointer.to_string());
            }
            for (key, value) in map {
                unclosed_nodes(value, &format!("{pointer}/{key}"), unclosed);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                unclosed_nodes(item, &format!("{pointer}/{index}"), unclosed);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[test]
fn an_unclosed_nested_object_node_is_found() {
    let mut unclosed = Vec::new();
    unclosed_nodes(
        &serde_json::json!({
            "type": "object",
            "additionalProperties": false,
            "required": [],
            "anyOf": [{"type": "object", "required": []}],
            "properties": {"a": {"properties": {}, "additionalProperties": true}}
        }),
        "",
        &mut unclosed,
    );
    assert_eq!(unclosed, ["/anyOf/0", "/properties/a"]);
}

#[tokio::test]
async fn every_listed_tool_schema_is_closed() {
    for tool in all_tools().await {
        let v = Value::Object((*tool.input_schema).clone());
        assert_eq!(
            v["additionalProperties"],
            Value::Bool(false),
            "tool {} root schema must be closed",
            tool.name
        );
        // Every advertised tool's root schema must declare `required`
        // explicitly (either `[]` for all-optional/no-arg tools or a
        // populated array), so deterministic scanners don't flag a missing
        // `required` key.
        let required = v
            .get("required")
            .unwrap_or_else(|| panic!("tool {} root schema must declare `required`", tool.name));
        assert!(
            required.is_array(),
            "tool {} root `required` must be an array, got {required}",
            tool.name
        );
    }
}

#[tokio::test]
async fn every_listed_tool_has_a_closed_output_schema() {
    for tool in all_tools().await {
        let output = tool
            .output_schema
            .as_ref()
            .unwrap_or_else(|| panic!("tool {} must advertise an output schema", tool.name));
        let v = Value::Object((**output).clone());
        let serialized = v.to_string();
        assert!(
            serialized.contains("\"additionalProperties\":false"),
            "tool {} output schema must have its object node(s) closed: {serialized}",
            tool.name
        );
    }
}

/// The served list must already be closed: closing a copy of each served
/// schema would change nothing.
#[tokio::test]
async fn served_tool_schemas_are_already_closed() {
    for tool in all_tools().await {
        let mut unclosed = Vec::new();
        unclosed_nodes(
            &Value::Object((*tool.input_schema).clone()),
            "",
            &mut unclosed,
        );
        assert_eq!(
            unclosed,
            Vec::<String>::new(),
            "tool {} served input schema must already be closed",
            tool.name
        );

        if let Some(output) = tool.output_schema.as_ref() {
            let mut unclosed_output = Vec::new();
            unclosed_nodes(&Value::Object((**output).clone()), "", &mut unclosed_output);
            assert_eq!(
                unclosed_output,
                Vec::<String>::new(),
                "tool {} served output schema must already be closed",
                tool.name
            );
        }
    }
}

#[tokio::test]
async fn served_parameterless_tool_declares_closed_empty_input() {
    let tools = all_tools().await;
    let tool = tools
        .iter()
        .find(|tool| tool.name == "profilarr_get_status")
        .expect("profilarr_get_status is served");
    assert_eq!(
        tool.input_schema["additionalProperties"],
        Value::Bool(false),
        "profilarr_get_status served input schema must be closed"
    );
    assert_eq!(
        tool.input_schema["required"],
        Value::Array(Vec::new()),
        "profilarr_get_status served input schema must declare `required: []`"
    );
}

type AnnotationHints = (Option<bool>, Option<bool>, Option<bool>, Option<bool>);

const EXPECTED_ANNOTATIONS: [(&str, AnnotationHints); 18] = [
    (
        "profilarr_create_backup",
        (Some(false), Some(false), Some(false), Some(false)),
    ),
    (
        "profilarr_create_database",
        (Some(false), Some(false), Some(false), Some(true)),
    ),
    (
        "profilarr_delete_backup",
        (Some(false), Some(true), Some(true), Some(false)),
    ),
    (
        "profilarr_delete_database",
        (Some(false), Some(true), Some(true), Some(false)),
    ),
    (
        "profilarr_get_announcement",
        (Some(false), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_get_backup_settings",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_get_database",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_get_health",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_get_job",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_get_openapi_summary",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_get_status",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_list_announcements",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_list_arr_instances",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_list_backups",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_list_databases",
        (Some(true), Some(false), Some(true), Some(false)),
    ),
    (
        "profilarr_sync_database",
        (Some(false), Some(false), Some(false), Some(true)),
    ),
    (
        "profilarr_update_backup_settings",
        (Some(false), Some(true), Some(true), Some(false)),
    ),
    (
        "profilarr_update_database",
        (Some(false), Some(false), Some(true), Some(false)),
    ),
];

#[tokio::test]
async fn tool_annotations_are_complete() {
    let mut expectations: HashMap<&str, AnnotationHints> =
        EXPECTED_ANNOTATIONS.into_iter().collect();
    for tool in all_tools().await {
        let ann = tool
            .annotations
            .as_ref()
            .unwrap_or_else(|| panic!("tool {} must have annotations", tool.name));
        assert!(
            ann.title.as_ref().is_some_and(|t| !t.is_empty()),
            "tool {} must have a non-empty title",
            tool.name
        );
        assert!(
            tool.name.starts_with("profilarr_"),
            "tool {} must be service-prefixed",
            tool.name
        );
        let expected = expectations
            .remove(tool.name.as_ref())
            .unwrap_or_else(|| panic!("tool {} is missing from annotation table", tool.name));
        assert_eq!(
            (
                ann.read_only_hint,
                ann.destructive_hint,
                ann.idempotent_hint,
                ann.open_world_hint,
            ),
            expected,
            "{} annotations differ",
            tool.name
        );
    }
    assert!(
        expectations.is_empty(),
        "annotation table contains tools absent from router: {expectations:?}"
    );
}

/// Every catalogue tool's face and policy, by tool name.
fn catalogue_faces() -> HashMap<&'static str, (&'static str, profilarr_catalog::Policy)> {
    use profilarr_catalog::mcp::McpOperation;
    use profilarr_catalog::{Visitor, visit};

    struct Faces(HashMap<&'static str, (&'static str, profilarr_catalog::Policy)>);
    impl Visitor for Faces {
        fn mcp<O: McpOperation>(&mut self) {
            let Some(face) = O::SPEC.adapters.mcp() else {
                panic!("{} is an MCP operation without an MCP face", O::SPEC.name);
            };
            self.0.insert(face.name, (face.title, O::SPEC.policy));
        }
    }
    let mut faces = Faces(HashMap::new());
    visit(&mut faces);
    faces.0
}

#[tokio::test]
async fn every_tool_title_and_annotation_comes_from_its_catalogue_entry() {
    let faces = catalogue_faces();
    let tools = all_tools().await;
    assert_eq!(tools.len(), faces.len());
    for tool in &tools {
        let (title, policy) = faces[tool.name.as_ref()];
        let annotations = tool.annotations.as_ref().expect("annotations");
        assert_eq!(tool.title.as_deref(), Some(title), "{}", tool.name);
        assert_eq!(annotations.title.as_deref(), Some(title), "{}", tool.name);
        assert_eq!(
            (
                annotations.read_only_hint,
                annotations.destructive_hint,
                annotations.idempotent_hint,
                annotations.open_world_hint,
            ),
            (
                Some(policy.read_only),
                policy.destructive,
                Some(policy.idempotent),
                Some(policy.open_world),
            ),
            "{}",
            tool.name
        );
    }
}

#[tokio::test]
async fn every_tool_states_its_destructive_hint() {
    // Every tool (read-only and write) declares destructive_hint explicitly so
    // clients never rely on protocol defaults.
    for tool in all_tools().await {
        let ann = tool
            .annotations
            .as_ref()
            .unwrap_or_else(|| panic!("tool {} must have annotations", tool.name));
        assert!(
            ann.destructive_hint.is_some(),
            "tool {} must set destructive_hint explicitly",
            tool.name
        );
        if ann.read_only_hint == Some(true) {
            assert_eq!(
                ann.destructive_hint,
                Some(false),
                "read-only tool {} must set destructive_hint to false",
                tool.name
            );
        }
    }
}

#[tokio::test]
async fn router_lists_exact_operator_surface() {
    let mut names: Vec<String> = all_tools()
        .await
        .iter()
        .map(|tool| tool.name.to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "profilarr_create_backup",
            "profilarr_create_database",
            "profilarr_delete_backup",
            "profilarr_delete_database",
            "profilarr_get_announcement",
            "profilarr_get_backup_settings",
            "profilarr_get_database",
            "profilarr_get_health",
            "profilarr_get_job",
            "profilarr_get_openapi_summary",
            "profilarr_get_status",
            "profilarr_list_announcements",
            "profilarr_list_arr_instances",
            "profilarr_list_backups",
            "profilarr_list_databases",
            "profilarr_sync_database",
            "profilarr_update_backup_settings",
            "profilarr_update_database",
        ]
    );
}

/// Pins the advertised protocol version. This server names its version
/// explicitly rather than following `ProtocolVersion::LATEST`, so an SDK
/// upgrade cannot silently change it.
#[test]
fn advertises_current_protocol_version() {
    use rmcp::ServerHandler;
    use rmcp::model::ProtocolVersion;

    let tools = app_tools();
    assert_eq!(
        tools.get_info().protocol_version,
        ProtocolVersion::V_2026_07_28
    );
}

/// The server must identify itself, not the SDK. `Implementation::default()`
/// and `from_build_env()` both expand `env!` inside rmcp, so they report
/// `"rmcp"` at rmcp's version which would tell clients this server is
/// version 3.0.0. Guards against a well-meaning revert to either.
#[test]
fn identifies_itself_rather_than_the_sdk() {
    use rmcp::ServerHandler;

    let tools = app_tools();
    let server_info = tools.get_info().server_info;

    assert_eq!(server_info.name, env!("CARGO_PKG_NAME"));
    assert_eq!(server_info.version, env!("CARGO_PKG_VERSION"));
    assert_ne!(
        server_info.name, "rmcp",
        "server_info must not report the SDK's identity"
    );
}

/// Schemas are closed once at construction: every `get_tool` hands out the
/// same schema `Arc` instead of a fresh deep copy.
#[test]
fn get_tool_shares_the_closed_schema() {
    use rmcp::ServerHandler;
    use std::sync::Arc;

    let tools = app_tools();
    let first = tools
        .get_tool("profilarr_create_database")
        .expect("tool is advertised");
    let second = tools
        .get_tool("profilarr_create_database")
        .expect("tool is advertised");
    assert_eq!(
        first.input_schema["additionalProperties"],
        Value::Bool(false)
    );
    assert!(Arc::ptr_eq(&first.input_schema, &second.input_schema));
}

#[tokio::test]
async fn list_output_schema_titles_name_the_item_kind() {
    let tools = all_tools().await;
    for (name, title) in [
        ("profilarr_list_arr_instances", "ArrInstanceViewList"),
        ("profilarr_list_databases", "DatabaseInstanceViewList"),
        ("profilarr_list_backups", "BackupFileViewList"),
        (
            "profilarr_list_announcements",
            "AnnouncementSummaryViewList",
        ),
    ] {
        let tool = tools
            .iter()
            .find(|tool| tool.name == name)
            .expect("list tool");
        let output = tool.output_schema.as_ref().expect("output schema");
        assert_eq!(output["title"], title, "{name}");
        assert!(!output["title"].as_str().unwrap().contains("_for_"));
    }
}

/// Wire flags decode from `0`/`1` but serialize as booleans, so every tool
/// returning a flagged model must advertise `boolean` for those fields.
#[tokio::test]
async fn wire_flag_output_schemas_are_boolean() {
    const DATABASE_FLAGS: &[&str] = &["auto_pull", "enabled", "is_private", "local_ops_enabled"];
    const COMPACT_DATABASE_FLAGS: &[&str] = &["auto_pull", "enabled"];
    let tools = all_tools().await;
    for (name, model, flags) in [
        (
            "profilarr_list_arr_instances",
            "ArrInstance",
            &["enabled"][..],
        ),
        (
            "profilarr_list_arr_instances",
            "CompactArrInstance",
            &["enabled"][..],
        ),
        (
            "profilarr_list_databases",
            "DatabaseInstance",
            DATABASE_FLAGS,
        ),
        (
            "profilarr_list_databases",
            "CompactDatabase",
            COMPACT_DATABASE_FLAGS,
        ),
        ("profilarr_get_database", "DatabaseInstance", DATABASE_FLAGS),
        (
            "profilarr_get_database",
            "CompactDatabase",
            COMPACT_DATABASE_FLAGS,
        ),
        (
            "profilarr_create_database",
            "DatabaseInstance",
            DATABASE_FLAGS,
        ),
        (
            "profilarr_update_database",
            "DatabaseInstance",
            DATABASE_FLAGS,
        ),
    ] {
        let tool = tools
            .iter()
            .find(|tool| tool.name == name)
            .expect("tool is advertised");
        let output = Value::Object((**tool.output_schema.as_ref().expect("output schema")).clone());
        let node = titled(&output, model)
            .or_else(|| output["$defs"].get(model))
            .unwrap_or_else(|| panic!("{name} has no {model} schema: {output}"));
        for flag in flags {
            assert_eq!(
                node["properties"][flag]["type"], "boolean",
                "{name} {model}.{flag}: {node}"
            );
        }
    }
}

/// The first schema node under `schema` titled `title`.
fn titled<'a>(schema: &'a Value, title: &str) -> Option<&'a Value> {
    match schema {
        Value::Object(map) if map.get("title") == Some(&Value::from(title)) => Some(schema),
        Value::Object(map) => map.values().find_map(|value| titled(value, title)),
        Value::Array(items) => items.iter().find_map(|item| titled(item, title)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

#[test]
fn instructions_hold_only_cross_cutting_rules() {
    use rmcp::ServerHandler;

    let instructions = app_tools().get_info().instructions.unwrap();
    assert!(instructions.len() < 2048, "{} bytes", instructions.len());
    assert!(instructions.contains("annotated destructive asks for confirmation"));
    for tool in catalogue_faces().keys() {
        assert!(!instructions.contains(tool), "names {tool}");
    }
    assert!(!instructions.contains("profilarr_"), "names a tool");
    assert!(!instructions.contains("profilarr "), "names a CLI command");
}

/// The most bytes a tool's serialized input schema may take.
const INPUT_SCHEMA_CAP: usize = 4 * 1024;
/// The most bytes a tool's serialized output schema may take.
const OUTPUT_SCHEMA_CAP: usize = 8 * 1024;

/// The JSON pointers of every object schema node under `node` that accepts
/// properties it does not declare. A node that only combines other schemas
/// with `anyOf` is not an object node itself; its branches are.
fn open_object_nodes(node: &Value, pointer: &str, open: &mut Vec<String>) {
    match node {
        Value::Object(map) => {
            let combines = ["anyOf", "oneOf", "allOf"]
                .iter()
                .any(|key| map.contains_key(*key));
            let object = map.contains_key("properties")
                || (map.get("type") == Some(&Value::from("object")) && !combines);
            if object && map.get("additionalProperties") != Some(&Value::Bool(false)) {
                open.push(pointer.to_string());
            }
            for (key, value) in map {
                open_object_nodes(value, &format!("{pointer}/{key}"), open);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                open_object_nodes(item, &format!("{pointer}/{index}"), open);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[tokio::test]
async fn every_schema_fits_its_cap_and_closes_every_object_node() {
    for tool in all_tools().await {
        let input = Value::Object((*tool.input_schema).clone());
        let output = Value::Object((**tool.output_schema.as_ref().expect("output schema")).clone());
        for (kind, schema, cap) in [
            ("input", &input, INPUT_SCHEMA_CAP),
            ("output", &output, OUTPUT_SCHEMA_CAP),
        ] {
            let bytes = schema.to_string().len();
            assert!(bytes <= cap, "{} {kind} schema is {bytes} bytes", tool.name);
            let mut open = Vec::new();
            open_object_nodes(schema, "", &mut open);
            assert_eq!(open, Vec::<String>::new(), "{} {kind} schema", tool.name);
        }
        assert_eq!(output["type"], "object", "{} output root", tool.name);
    }
}

#[test]
fn an_open_nested_object_node_is_found() {
    let mut open = Vec::new();
    open_object_nodes(
        &serde_json::json!({
            "type": "object",
            "additionalProperties": false,
            "anyOf": [{"type": "object"}],
            "properties": {"a": {"properties": {}}}
        }),
        "",
        &mut open,
    );
    assert_eq!(open, ["/anyOf/0", "/properties/a"]);
}
