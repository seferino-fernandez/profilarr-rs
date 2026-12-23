//! Tool schemas: the input and output schemas generated for each tool, and
//! closing every object schema so tool inputs reject unexpected properties.

use std::sync::Arc;

use rmcp::model::JsonObject;
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value};

/// The draft 2020-12 schema of `T`, for serializing when `serialize` is set
/// and for deserializing otherwise, without its top-level description.
fn root_schema<T: JsonSchema>(serialize: bool) -> Arc<JsonObject> {
    let settings = SchemaSettings::draft2020_12();
    let settings = if serialize {
        settings.for_serialize()
    } else {
        settings.for_deserialize()
    };
    let mut schema = settings.into_generator().into_root_schema_for::<T>();
    let object = schema.ensure_object();
    object.remove("description");
    Arc::new(std::mem::take(object))
}

/// The input schema of a tool whose arguments decode as `P`, without its
/// top-level title.
pub(super) fn input_schema<P: JsonSchema>() -> Arc<JsonObject> {
    let mut schema = root_schema::<P>(false);
    Arc::make_mut(&mut schema).remove("title");
    schema
}

/// The output schema of a tool returning `R`, describing what serde emits:
/// models carrying wire flags decode `0`/`1` but serialize `true`/`false`.
pub(super) fn output_schema<R: JsonSchema>() -> Arc<JsonObject> {
    root_schema::<R>(true)
}

/// Recursively sets `additionalProperties: false` on every object schema node
/// within a JSON Schema value: the root, nested `properties`, `items`, and any
/// `$defs`/`definitions`. Idempotent.
pub(super) fn close_object_schemas(schema: &mut Value) {
    match schema {
        Value::Object(map) => {
            close_object_map(map);
        }
        Value::Array(items) => {
            for item in items {
                close_object_schemas(item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// Closes a single object schema map in place: for every object schema node it
/// sets `additionalProperties: false` and `required: []` when those keys are
/// absent, then recurses into nested values. Idempotent.
///
/// An object node without `properties` that only combines branches with
/// `anyOf`, `oneOf` or `allOf` stays open: closing it would reject every
/// property its branches declare. The branches are closed instead.
///
/// The empty `required: []` truthfully declares "no fields are required" for
/// parameterless/all-optional tools (schemars omits the key entirely when a
/// struct has no mandatory fields), satisfying scanners that require an explicit
/// `required` declaration. An existing `required` array is preserved verbatim.
pub(super) fn close_object_map(map: &mut Map<String, Value>) {
    let combines = ["anyOf", "oneOf", "allOf"]
        .into_iter()
        .any(|key| map.contains_key(key));
    let is_object_schema = map.contains_key("properties")
        || (map.get("type").and_then(Value::as_str) == Some("object") && !combines);
    if is_object_schema {
        if !map.contains_key("additionalProperties") {
            map.insert("additionalProperties".to_string(), Value::Bool(false));
        }
        if !map.contains_key("required") {
            map.insert("required".to_string(), Value::Array(Vec::new()));
        }
    }
    for (_key, value) in map.iter_mut() {
        close_object_schemas(value);
    }
}

#[cfg(test)]
mod tests {
    use super::close_object_schemas;
    use serde_json::json;

    #[test]
    fn closes_top_level_object() {
        let mut schema = json!({"type": "object", "properties": {"a": {"type": "string"}}});
        close_object_schemas(&mut schema);
        assert_eq!(schema["additionalProperties"], json!(false));
        assert_eq!(schema["required"], json!([]));
    }

    #[test]
    fn closes_nested_object_and_defs() {
        let mut schema = json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {"type": "object", "properties": {"x": {"type": "number"}}}
                }
            },
            "$defs": {"Inner": {"type": "object", "properties": {"y": {"type": "string"}}}}
        });
        close_object_schemas(&mut schema);
        assert_eq!(schema["additionalProperties"], json!(false));
        assert_eq!(schema["required"], json!([]));
        assert_eq!(
            schema["properties"]["items"]["items"]["additionalProperties"],
            json!(false)
        );
        assert_eq!(
            schema["properties"]["items"]["items"]["required"],
            json!([])
        );
        assert_eq!(
            schema["$defs"]["Inner"]["additionalProperties"],
            json!(false)
        );
        assert_eq!(schema["$defs"]["Inner"]["required"], json!([]));
    }

    #[test]
    fn closes_empty_no_arg_object() {
        let mut schema = json!({"type": "object", "properties": {}});
        close_object_schemas(&mut schema);
        assert_eq!(schema["additionalProperties"], json!(false));
        assert_eq!(schema["required"], json!([]));
    }

    #[test]
    fn inserts_empty_required_when_absent() {
        let mut schema = json!({"type": "object", "properties": {"a": {"type": "string"}}});
        assert!(schema.get("required").is_none());
        close_object_schemas(&mut schema);
        assert_eq!(schema["required"], json!([]));
    }

    #[test]
    fn preserves_existing_non_empty_required() {
        // A populated `required` (e.g. from schemars for a mandatory field) must
        // be preserved verbatim, never overwritten or emptied.
        let mut schema = json!({
            "type": "object",
            "properties": {"id": {"type": "string"}},
            "required": ["id"]
        });
        close_object_schemas(&mut schema);
        assert_eq!(schema["required"], json!(["id"]));
        assert_eq!(schema["additionalProperties"], json!(false));
    }

    #[test]
    fn preserves_existing_additional_properties() {
        let mut schema = json!({"type": "object", "additionalProperties": true});
        close_object_schemas(&mut schema);
        assert_eq!(schema["additionalProperties"], json!(true));
    }

    #[test]
    fn leaves_non_object_schema_unchanged() {
        let mut schema = json!({"type": "string"});
        close_object_schemas(&mut schema);
        assert_eq!(schema, json!({"type": "string"}));
    }

    #[test]
    fn leaves_an_object_that_only_combines_branches_open_and_closes_the_branches() {
        let mut schema = json!({
            "type": "object",
            "anyOf": [{"type": "object", "properties": {"a": {"type": "string"}}}]
        });
        close_object_schemas(&mut schema);
        assert_eq!(
            schema,
            json!({
                "type": "object",
                "anyOf": [{
                    "type": "object",
                    "properties": {"a": {"type": "string"}},
                    "additionalProperties": false,
                    "required": []
                }]
            })
        );
    }

    #[test]
    fn closes_object_type_without_properties() {
        let mut schema = json!({"type": "object"});
        close_object_schemas(&mut schema);
        assert_eq!(
            schema,
            json!({"type": "object", "additionalProperties": false, "required": []})
        );
    }
}
