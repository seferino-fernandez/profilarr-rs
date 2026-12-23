//! Reads the response fixtures `profilarr-core` keeps for every operation.

/// The fixture directory, shared with the core tests rather than copied.
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../profilarr-core/tests/fixtures/v1"
);

/// Reads the response fixture `<name>.json`.
#[expect(
    clippy::unwrap_used,
    reason = "a missing or malformed fixture is a broken test setup"
)]
pub(crate) fn fixture(name: &str) -> serde_json::Value {
    let path = std::path::Path::new(FIXTURES).join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Reads the response fixture `<name>.json` with the member at the JSON
/// `pointer` replaced by `value`.
#[expect(
    clippy::unwrap_used,
    reason = "a pointer that names no fixture member is a broken test setup"
)]
pub(crate) fn fixture_with(
    name: &str,
    pointer: &str,
    value: serde_json::Value,
) -> serde_json::Value {
    let mut body = fixture(name);
    *body.pointer_mut(pointer).unwrap() = value;
    body
}
