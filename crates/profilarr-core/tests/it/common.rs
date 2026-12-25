//! Fixtures and in-memory client setup shared by the suite.

use std::assert_matches;

use profilarr_core::models::{AnnouncementId, BackupName, BackupUploadName, DatabaseId, JobId};
use profilarr_core::testing::{InMemory, RecordedBody, RecordedRequest};
use profilarr_core::{Error, Method, ProfilarrClient, ProfilarrClientBuilder, SecretString};
use serde_json::Value;

/// The response fixtures, one directory per API version.
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/v1");

/// A base URL that refuses every connection, because nothing listens on
/// port 1.
///
/// A port that is bound but not listening would not do: macOS ignores
/// connections to it.
pub(super) const REFUSING_URL: &str = "http://127.0.0.1:1";

/// Reads the response fixture `<name>.json`.
pub(super) fn fixture(name: &str) -> Value {
    let path = std::path::Path::new(FIXTURES).join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("reading {}: {error}", path.display()))
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Reads the fixture `<name>.json` and applies `edit`.
pub(super) fn fixture_with(name: &str, edit: impl FnOnce(&mut Value)) -> Value {
    let mut body = fixture(name);
    edit(&mut body);
    body
}

/// Builds a database id the fixtures use.
pub(super) fn database_id(value: i64) -> DatabaseId {
    DatabaseId::try_from(value).unwrap()
}

/// Builds a job id the fixtures use.
pub(super) fn job_id(value: i64) -> JobId {
    JobId::try_from(value).unwrap()
}

/// Builds an announcement id the fixtures use.
pub(super) fn announcement_id(value: &str) -> AnnouncementId {
    value.parse().unwrap()
}

/// Parses a stored backup name the fixtures use.
pub(super) fn backup_name(value: &str) -> BackupName {
    value.parse().unwrap()
}

/// Parses an upload name the fixtures use.
pub(super) fn upload_name(value: &str) -> BackupUploadName {
    value.parse().unwrap()
}

/// Parses a fixture timestamp.
pub(super) fn at(value: &str) -> jiff::Timestamp {
    value.parse().unwrap()
}

/// Drops the `null` members of a wire object, matching how models omit `None`.
pub(super) fn without_nulls(mut value: Value) -> Value {
    value
        .as_object_mut()
        .unwrap()
        .retain(|_, member| !member.is_null());
    value
}

/// The message of a 403 whose body names no reason.
pub(super) const FORBIDDEN_FALLBACK: &str =
    "the API key does not have access to this permission area";

/// Asserts that `error` is [`Error::Forbidden`] carrying `expected`.
pub(super) fn assert_forbidden(error: &Error, expected: &str) {
    assert_matches!(
        error,
        Error::Forbidden { message } if message == expected,
        "expected {expected:?}"
    );
}

/// Builds a client with the API key `test-key` whose requests `upstream`
/// answers.
pub(super) fn client(upstream: &InMemory) -> ProfilarrClient {
    let key = SecretString::from("test-key");
    answered_by(upstream).api_key(key).build().unwrap()
}

/// Builds a client without an API key whose requests `upstream` answers.
pub(super) fn keyless(upstream: &InMemory) -> ProfilarrClient {
    answered_by(upstream).build().unwrap()
}

fn answered_by(upstream: &InMemory) -> ProfilarrClientBuilder {
    ProfilarrClient::builder().transport(upstream.clone())
}

/// Describes the request an operation is expected to send: `route` filled
/// with `path`, no query, and `body`.
pub(super) fn sent(
    method: Method,
    route: &'static str,
    path: &[&str],
    body: RecordedBody,
) -> RecordedRequest {
    RecordedRequest {
        method,
        route,
        path: path.iter().map(ToString::to_string).collect(),
        query: Vec::new(),
        body,
    }
}

/// Describes an expected request without a body.
pub(super) fn sent_empty(method: Method, route: &'static str, path: &[&str]) -> RecordedRequest {
    sent(method, route, path, RecordedBody::None)
}
