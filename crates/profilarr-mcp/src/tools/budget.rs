//! Bounds the serialized size of a whole tool result.

use rmcp::model::CallToolResult;

use super::error::tool_error;

/// A writer that only counts the bytes written to it, so measuring a value
/// never allocates a second serialization.
#[derive(Debug, Default)]
struct ByteCount(usize);

impl std::io::Write for ByteCount {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len());
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The text of a too-large result when the limit cannot hold even the
/// `response_too_large` diagnostic.
const TOO_LARGE: &str = "response_too_large";

/// The exact compact JSON size of `value`; `None` when it does not
/// serialize.
fn serialized_len(value: &impl serde::Serialize) -> Option<usize> {
    let mut count = ByteCount::default();
    serde_json::to_writer(&mut count, value).ok()?;
    Some(count.0)
}

/// Replaces a tool result whose whole serialization exceeds `max_bytes`
/// with a tool error telling the agent how to narrow the call.
///
/// When even that error exceeds `max_bytes`, its text is the bare
/// `response_too_large`.
pub(super) fn enforce_response_budget(result: CallToolResult, max_bytes: usize) -> CallToolResult {
    let Some(size) = serialized_len(&result) else {
        return tool_error("failed to measure the tool result");
    };
    if size <= max_bytes {
        return result;
    }
    let body = serde_json::json!({
        "error": "response_too_large",
        "bytes": size,
        "limit": max_bytes,
        "hint": "narrow the call: use a specific get_* tool for one item instead of a list, \
                 or pass verbose: false where the tool takes it"
    });
    let replacement = tool_error(body.to_string());
    if serialized_len(&replacement).is_some_and(|replacement_size| replacement_size <= max_bytes) {
        replacement
    } else {
        tool_error(TOO_LARGE)
    }
}

#[cfg(test)]
mod tests {
    use rmcp::model::{CallToolResult, ContentBlock};
    use serde_json::{Value, json};

    use super::{enforce_response_budget, serialized_len};

    /// A successful result whose whole serialization is exactly `bytes`.
    fn result_of(bytes: usize) -> CallToolResult {
        let empty = CallToolResult::success(vec![ContentBlock::text("")]);
        let padding = bytes.checked_sub(serialized_len(&empty).unwrap()).unwrap();
        CallToolResult::success(vec![ContentBlock::text("x".repeat(padding))])
    }

    fn body(result: &CallToolResult) -> Value {
        serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap()
    }

    #[test]
    fn a_result_one_byte_under_the_default_limit_passes_unchanged() {
        let result = result_of(65_535);
        assert_eq!(serialized_len(&result), Some(65_535));
        assert_eq!(enforce_response_budget(result.clone(), 65_536), result);
        let exact = result_of(65_536);
        assert_eq!(enforce_response_budget(exact.clone(), 65_536), exact);
    }

    #[test]
    fn an_oversize_success_becomes_a_response_too_large_error() {
        let guarded = enforce_response_budget(result_of(65_537), 65_536);

        assert_eq!(guarded.is_error, Some(true));
        assert_eq!(guarded.structured_content, None);
        let body = body(&guarded);
        assert_eq!(body["error"], "response_too_large");
        assert_eq!(body["bytes"], 65_537);
        assert_eq!(body["limit"], 65_536);
        let hint = body["hint"].as_str().unwrap();
        assert!(
            hint.contains("get_*") && hint.contains("verbose: false"),
            "{hint}"
        );
    }

    #[test]
    fn structured_content_counts_toward_the_limit() {
        #[expect(
            clippy::disallowed_methods,
            reason = "builds a structured result to measure, outside any tool"
        )]
        let result = CallToolResult::structured(json!({"blob": "x".repeat(1000)}));
        let text_only = serialized_len(&result.content).unwrap();
        let guarded = enforce_response_budget(result, text_only + 50);
        assert_eq!(body(&guarded)["error"], "response_too_large");
    }

    #[test]
    fn a_limit_too_small_for_the_diagnostic_gets_the_bare_code() {
        let guarded = enforce_response_budget(result_of(200), 100);
        assert_eq!(guarded.is_error, Some(true));
        assert_eq!(
            guarded.content[0].as_text().unwrap().text,
            "response_too_large"
        );
    }
}
