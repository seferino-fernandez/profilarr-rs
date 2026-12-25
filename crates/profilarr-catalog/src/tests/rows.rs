//! Each operation sends exactly the request of its row, and its output
//! fills the table view's columns.

use std::collections::BTreeMap;

use profilarr_core::testing::Canned;
use serde_json::json;

use super::specs::specs;
use super::table::{ARCHIVE, UPLOAD, first_row, request_table, send, uncovered};
use crate::View;

#[test]
fn every_operation_has_exactly_one_request_row() {
    let scratch = tempfile::tempdir().unwrap();
    let rows = request_table(scratch.path());
    let (missing, unknown) = uncovered(&rows, &specs());
    assert!(
        missing.is_empty(),
        "operations without a request row: {missing:?}"
    );
    assert!(unknown.is_empty(), "rows for no operation: {unknown:?}");
    assert_eq!(rows.len(), specs().len(), "an operation has two rows");
}

#[test]
fn a_dropped_row_is_reported_by_operation_name() {
    let scratch = tempfile::tempdir().unwrap();
    let rows = request_table(scratch.path())
        .into_iter()
        .filter(|row| row.operation != "sync_database")
        .collect::<Vec<_>>();
    assert_eq!(uncovered(&rows, &specs()), (vec!["sync_database"], vec![]));
}

#[tokio::test(flavor = "multi_thread")]
async fn every_operation_sends_exactly_its_row_request() {
    let scratch = tempfile::tempdir().unwrap();
    tokio::fs::write(scratch.path().join(UPLOAD), ARCHIVE)
        .await
        .unwrap();
    for row in request_table(scratch.path()) {
        let operation = row.operation;
        let expected = row.expected();
        let (output, requests) = send(row).await;
        assert!(output.is_ok(), "{operation}: {output:?}");
        assert_eq!(requests, [expected], "{operation}");
    }
    #[cfg(feature = "cli")]
    assert_eq!(
        tokio::fs::read(scratch.path().join("downloaded.tar.gz"))
            .await
            .unwrap(),
        ARCHIVE
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn every_table_column_reads_a_value_of_the_output() {
    let scratch = tempfile::tempdir().unwrap();
    tokio::fs::write(scratch.path().join(UPLOAD), ARCHIVE)
        .await
        .unwrap();
    let views = specs()
        .into_iter()
        .map(|spec| (spec.name, spec.view))
        .collect::<BTreeMap<_, _>>();
    for row in request_table(scratch.path()) {
        let operation = row.operation;
        let (output, _) = send(row).await;
        let output = output.unwrap();
        match views[operation] {
            View::Table(columns) => {
                for column in columns {
                    assert!(
                        first_row(&output)
                            .pointer(column.pointer)
                            .is_some_and(|value| !value.is_null()),
                        "{operation}: {} in {output}",
                        column.pointer
                    );
                }
            }
            View::Document => assert_eq!(operation, "get_openapi"),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_openapi_document_is_returned_as_profilarr_sent_it() {
    let scratch = tempfile::tempdir().unwrap();
    let rows = request_table(scratch.path());
    let openapi = rows
        .into_iter()
        .find(|row| row.operation == "get_openapi")
        .unwrap();
    let document = json!({
        "description": "key test-key, see https://user:pass@example.test/?token=abc",
        "components": {"securitySchemes": {"apiKey": {"type": "apiKey", "in": "header"}}},
    });
    let (output, _) = send(openapi.answered_with(Canned::json(&document))).await;
    assert_eq!(output.unwrap(), document);
}
