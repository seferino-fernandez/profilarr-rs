//! The text of a failed tool call: written for an agent, and pointing at its
//! next step when there is a clear one.

use profilarr_core::Error;
use rmcp::model::{CallToolResult, ContentBlock};

/// A failed tool call carrying `message` as its one text block.
pub(super) fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// [`Error::public_message`], then how to `check` on a write that may have
/// taken effect.
pub(super) fn error_text(error: &Error, check: Option<&str>) -> String {
    let text = error.public_message();
    match check {
        Some(check) if error.outcome_unknown() => {
            format!("{text}; the request may have reached Profilarr; {check} before retrying")
        }
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use profilarr_core::{Error, TimeoutKind};

    use super::error_text;

    const CHECK: Option<&str> = Some("check with profilarr_list_databases");

    #[test]
    fn only_a_write_whose_outcome_is_unknown_says_how_to_check_before_retrying() {
        let timeout = Error::Timeout {
            kind: TimeoutKind::Transfer,
        };
        assert_eq!(
            error_text(&timeout, CHECK),
            "request timed out (raise PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS); \
             the request may have reached Profilarr; \
             check with profilarr_list_databases before retrying"
        );
        assert_eq!(
            error_text(&timeout, None),
            "request timed out (raise PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS)"
        );
    }

    #[test]
    fn a_definite_not_found_has_no_hint() {
        assert_eq!(
            error_text(
                &Error::NotFound {
                    kind: "database",
                    id: "7".to_string(),
                    message: "Database not found".to_string(),
                },
                CHECK
            ),
            "database 7 not found (404): Database not found"
        );
    }
}
