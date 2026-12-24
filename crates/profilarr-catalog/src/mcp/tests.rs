//! Unit checks of the MCP result types.

use serde_json::json;
use serde_json::value::to_raw_value;

use super::{Items, OpenApiSummary, Verbose, VerboseArgs};
use crate::ops::NoParams;

#[test]
fn verbose_arguments_carry_the_choice_and_no_parameters() {
    for verbose in [false, true] {
        assert_eq!(VerboseArgs { verbose }.split(), (NoParams {}, verbose));
    }
}

#[test]
fn items_count_what_they_hold() {
    let items = Items::from(vec![1, 2, 3]);
    assert_eq!(items.count, 3);
    assert_eq!(items.items, [1, 2, 3]);
    assert_eq!(
        serde_json::to_value(&items).unwrap(),
        json!({"items": [1, 2, 3], "count": 3})
    );
}

#[test]
fn an_openapi_summary_lists_sorted_operations() {
    let document = to_raw_value(&json!({
        "info": {"title": "Profilarr", "version": "2.1.0"},
        "paths": {
            "/z": {"post": {}, "get": {}},
            "/a": {"delete": {}, "parameters": []}
        }
    }))
    .unwrap();
    let summary = OpenApiSummary::from_document(&document).unwrap();
    assert_eq!(
        summary,
        OpenApiSummary {
            title: "Profilarr".to_string(),
            version: "2.1.0".to_string(),
            path_count: 2,
            operations: vec![
                "DELETE /a".to_string(),
                "GET /z".to_string(),
                "POST /z".to_string()
            ],
        }
    );
}

#[test]
fn a_document_without_info_does_not_summarize() {
    let document = to_raw_value(&json!({"paths": {}})).unwrap();
    OpenApiSummary::from_document(&document).unwrap_err();
}
