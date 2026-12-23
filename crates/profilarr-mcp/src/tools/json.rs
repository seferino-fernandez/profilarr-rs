//! [`Json`]: the one way a successful tool result is built.
//!
//! It replaces rmcp's `Json` wrapper, which `clippy.toml` bans: it takes an
//! operation's [`Redacted`] result, so nothing unredacted can reach a client,
//! and moves the redacted JSON into the structured content without copying
//! it. The text block is that JSON serialized once.

use profilarr_core::redact::Redacted;
use rmcp::model::CallToolResult;

/// A tool's redacted structured output.
pub(super) struct Json<T>(pub(super) Redacted<T>);

impl<T> Json<T> {
    /// The successful tool result: the redacted JSON as structured content
    /// and as one text block.
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place a structured result is built, always from a Redacted value"
    )]
    pub(super) fn into_result(self) -> CallToolResult {
        CallToolResult::structured(self.0.into_value())
    }
}

#[cfg(test)]
mod tests {
    use profilarr_core::redact::Redacted;
    use serde_json::{Value, json};

    use super::Json;

    /// The address of the heap buffer of the string under `key`.
    fn buffer(value: &Value, key: &str) -> *const u8 {
        value[key].as_str().unwrap().as_ptr()
    }

    #[test]
    fn a_result_moves_the_redacted_value_and_serializes_its_text_once() {
        let redacted = Redacted::new(&json!({
            "blob": "x".repeat(4096),
            "apiKey": "sentinel-secret",
        }))
        .unwrap();
        let before = buffer(redacted.as_value(), "blob");

        let result = Json(redacted).into_result();

        let structured = result.structured_content.as_ref().unwrap();
        assert_eq!(buffer(structured, "blob"), before);
        assert_eq!(structured["apiKey"], "********");
        assert_eq!(result.content.len(), 1);
        let text = &result.content[0].as_text().unwrap().text;
        assert_eq!(text, &serde_json::to_string(structured).unwrap());
        assert!(!text.contains("sentinel-secret"));
        assert_eq!(result.is_error, Some(false));
    }
}
