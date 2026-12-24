//! The text of a failed tool call: written for an agent, and pointing at its
//! next step when there is a clear one.

use profilarr_core::Error;
use rmcp::model::{CallToolResult, ContentBlock};

/// A failed tool call carrying `message` as its one text block.
pub(super) fn tool_error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// [`Error::public_message`], then the next step.
pub(super) fn error_text(error: &Error) -> String {
    let mut text = error.public_message().into_owned();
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use profilarr_core::models::JobId;
    use profilarr_core::{Error, TimeoutKind};

    use super::error_text;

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
                id: "7".to_string(),
                message: "Database not found".to_string(),
            }),
            "database 7 not found (404): Database not found"
        );
    }
}
