//! The text of a failed tool call: written for an agent, and pointing at its
//! next step when there is a clear one.

use profilarr_catalog::Policy;
use profilarr_core::Error;
use rmcp::model::{CallToolResult, ContentBlock};

/// A failed tool call carrying `message` as its one text block.
pub(super) fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// [`Error::public_message`], then the next step after a write under `policy`
/// that may have taken effect.
pub(super) fn error_text(error: &Error, policy: Policy) -> String {
    let mut text = error.public_message().into_owned();
    if !policy.read_only && error.outcome_unknown() {
        text.push_str("; the request may have reached Profilarr; list before retrying");
    }
    text
}

#[cfg(test)]
mod tests {
    use profilarr_catalog::Policy;
    use profilarr_core::{Error, TimeoutKind};

    use super::error_text;

    #[test]
    fn only_a_write_whose_outcome_is_unknown_says_to_list_before_retrying() {
        let timeout = Error::Timeout {
            kind: TimeoutKind::Transfer,
        };
        assert_eq!(
            error_text(&timeout, Policy::EXTERNAL_CREATE),
            "request timed out (raise PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS); \
             the request may have reached Profilarr; list before retrying"
        );
        assert_eq!(
            error_text(&timeout, Policy::READ),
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
                Policy::DELETE
            ),
            "database 7 not found (404): Database not found"
        );
    }
}
