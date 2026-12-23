//! The served OpenAPI document as a list of its operations.

use serde_json::Value;

/// The HTTP methods an OpenAPI path item can hold, in display order.
const METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

/// The headers of [`operations`].
pub(crate) const HEADERS: [&str; 3] = ["Method", "Path", "Summary"];

/// One `[method, path, summary]` row per operation in `document`.
pub(crate) fn operations(document: &Value) -> Vec<Vec<String>> {
    let Some(paths) = document.get("paths").and_then(Value::as_object) else {
        return Vec::new();
    };
    paths
        .iter()
        .flat_map(|(path, item)| {
            METHODS.iter().filter_map(move |method| {
                let operation = item.get(method)?;
                let summary = operation
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Some(vec![
                    method.to_ascii_uppercase(),
                    path.clone(),
                    summary.to_owned(),
                ])
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::operations;

    #[test]
    fn each_method_of_each_path_is_one_row() {
        let document = json!({"paths": {
            "/a": {"post": {"summary": "Make"}, "get": {}, "parameters": []},
            "/b": {"delete": {"summary": "Drop"}},
        }});
        assert_eq!(
            operations(&document),
            [
                ["GET", "/a", ""],
                ["POST", "/a", "Make"],
                ["DELETE", "/b", "Drop"],
            ]
        );
    }

    #[test]
    fn a_document_without_paths_has_no_rows() {
        assert_eq!(
            operations(&json!({"openapi": "3.1.0"})),
            [] as [Vec<String>; 0]
        );
    }
}
