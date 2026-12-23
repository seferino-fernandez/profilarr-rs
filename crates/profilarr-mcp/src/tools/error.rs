//! The text of a failed tool call: safe to show to an agent, and pointing at
//! its next step when there is a clear one.

use profilarr_catalog::Failure;
use profilarr_core::Error;
use rmcp::model::{CallToolResult, ContentBlock};

/// The most bytes of an upstream message a tool error carries.
const UPSTREAM_MESSAGE_LIMIT: usize = 512;

/// A failed tool call carrying `message` as its one text block.
pub(super) fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// The tool error of an operation that produced no output.
pub(super) fn failure_result(failure: &Failure) -> CallToolResult {
    tool_error(match failure {
        Failure::Profilarr(error) => error_text(error),
        Failure::Serialize(_) => "failed to serialize the tool result".to_string(),
    })
}

/// [`Error::public_message`], then Profilarr's own message for a rejected or
/// forbidden request, then the next step: never a URL, a response body, a
/// decoder message or a cause chain.
pub(super) fn error_text(error: &Error) -> String {
    let mut text = error.public_message().into_owned();
    let upstream = if let Error::Api(api) = error {
        Some(api.message())
    } else if let Error::Forbidden { message } = error {
        Some(message.as_str())
    } else {
        None
    };
    if let Some(upstream) = upstream
        .map(str::trim)
        .filter(|upstream| !upstream.is_empty())
    {
        text.push_str(": ");
        text.push_str(truncate(upstream, UPSTREAM_MESSAGE_LIMIT));
    }
    if let Some(hint) = hint(error) {
        text.push_str("; ");
        text.push_str(hint);
    }
    text
}

/// What the agent should do next after `error`, when there is a clear answer.
fn hint(error: &Error) -> Option<&str> {
    if matches!(error, Error::JobTimedOut { .. }) {
        Some("the job is still queued or running; poll with profilarr_get_job")
    } else if error.outcome_unknown() {
        Some("the request may have reached Profilarr; list before retrying")
    } else {
        None
    }
}

/// The longest prefix of `text` that fits `limit` bytes and ends on a
/// character boundary.
fn truncate(text: &str, limit: usize) -> &str {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    text.get(..end).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use profilarr_core::models::JobId;
    use profilarr_core::{Error, TimeoutKind};

    use super::{error_text, truncate};

    #[test]
    fn an_unknown_outcome_says_to_list_before_retrying() {
        assert_eq!(
            error_text(&Error::Timeout {
                kind: TimeoutKind::Transfer
            }),
            "request timed out (raise PROFILARR_HTTP_TRANSFER_TIMEOUT_SECS); \
             the request may have reached Profilarr; list before retrying"
        );
    }

    #[test]
    fn a_job_still_running_says_to_poll_the_job_tool() {
        let text = error_text(&Error::JobTimedOut {
            job_id: JobId::try_from(45).unwrap(),
            timeout: Duration::from_secs(5),
        });
        assert!(
            text.ends_with("; the job is still queued or running; poll with profilarr_get_job"),
            "{text}"
        );
        assert!(!text.contains("list before retrying"), "{text}");
    }

    #[test]
    fn a_definite_not_found_has_no_hint() {
        assert_eq!(
            error_text(&Error::NotFound {
                kind: "database",
                id: "7".to_string()
            }),
            "database 7 not found (404)"
        );
    }

    #[test]
    fn a_forbidden_request_carries_the_permission_area_message() {
        assert_eq!(
            error_text(&Error::Forbidden {
                message: "API key does not have read access to Arr".to_string()
            }),
            "permission denied (403): the API key does not have access to this permission \
             area: API key does not have read access to Arr"
        );
    }

    #[test]
    fn truncation_keeps_whole_characters() {
        assert_eq!(truncate("éé", 3), "é");
        assert_eq!(truncate("abc", 8), "abc");
    }
}
