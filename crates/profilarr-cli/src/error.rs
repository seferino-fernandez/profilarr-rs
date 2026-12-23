//! Why a run failed, the text it prints and the exit code it ends with.

use std::error::Error as _;
use std::fmt;
use std::io;
use std::process::ExitCode;

use profilarr_core::Error;

/// A failed run, by the exit code it ends with.
#[derive(Debug, thiserror::Error)]
pub(crate) enum CliError {
    /// The command line asked for something that cannot work, found before
    /// any request. Exits 2.
    #[error("{0}")]
    Usage(Report),
    /// Configuration, transport, Profilarr or output failed. Exits 1.
    #[error("{0}")]
    Runtime(Report),
    /// A check ran and reported failure. Exits 3.
    #[error("{0}")]
    CheckFailed(Report),
    /// Work was handed to Profilarr and has not finished. Exits 4.
    #[error("{0}")]
    Queued(Report),
}

impl CliError {
    /// A usage failure with one line of text.
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self::Usage(Report::new(message))
    }

    /// A runtime failure with one line of text.
    pub(crate) fn runtime(message: impl Into<String>) -> Self {
        Self::Runtime(Report::new(message))
    }

    /// A failed check with one line of text.
    pub(crate) fn check_failed(message: impl Into<String>) -> Self {
        Self::CheckFailed(Report::new(message))
    }

    /// Job `job_id` was queued and the run did not wait for it.
    pub(crate) fn job_queued(job_id: impl fmt::Display) -> Self {
        Self::Queued(Report::new(format!(
            "job {job_id} is queued; follow it with `profilarr jobs wait {job_id}`"
        )))
    }

    /// Adds `line` below the text unless a line above already contains it.
    #[must_use]
    pub(crate) fn note(mut self, line: impl Into<String>) -> Self {
        self.report_mut().push(&line.into());
        self
    }

    /// The exit code this failure ends the run with.
    pub(crate) fn exit_code(&self) -> ExitCode {
        match self {
            Self::Usage(_) => ExitCode::from(2),
            Self::Runtime(_) => ExitCode::FAILURE,
            Self::CheckFailed(_) => ExitCode::from(3),
            Self::Queued(_) => ExitCode::from(4),
        }
    }

    const fn report_mut(&mut self) -> &mut Report {
        match self {
            Self::Usage(report)
            | Self::Runtime(report)
            | Self::CheckFailed(report)
            | Self::Queued(report) => report,
        }
    }
}

/// The text of a failure: a headline, then each further cause on its own
/// line, none repeating a line above it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Report {
    lines: Vec<String>,
}

impl Report {
    fn new(headline: impl Into<String>) -> Self {
        Self {
            lines: vec![one_line(&headline.into())],
        }
    }

    fn push(&mut self, line: &str) {
        let line = one_line(line);
        if !line.is_empty() && !self.lines.iter().any(|above| above.contains(&line)) {
            self.lines.push(line);
        }
    }
}

impl fmt::Display for Report {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, line) in self.lines.iter().enumerate() {
            if index > 0 {
                formatter.write_str("\n  ")?;
            }
            formatter.write_str(line)?;
        }
        Ok(())
    }
}

/// Folds line breaks and other control characters into spaces, so upstream
/// text cannot forge further lines of the report.
fn one_line(text: &str) -> String {
    text.split(char::is_control)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned()
}

impl From<Error> for CliError {
    fn from(error: Error) -> Self {
        let mut report = Report::new(error.public_message());
        if let Some(upstream) = upstream_message(&error) {
            let headline = report.lines.swap_remove(0);
            let upstream = one_line(upstream);
            report = if upstream.is_empty() || headline.contains(&upstream) {
                Report::new(headline)
            } else {
                Report::new(format!("{headline}: {upstream}"))
            };
        }
        for cause in safe_causes(&error) {
            report.push(&cause);
        }
        if let Error::JobTimedOut { job_id, .. } = &error {
            report.push(&format!("check it with `profilarr jobs get {job_id}`"));
            return Self::Queued(report);
        }
        if matches!(error, Error::InvalidInput { .. }) {
            Self::Usage(report)
        } else {
            Self::Runtime(report)
        }
    }
}

/// Profilarr's own explanation, already capped and redacted by the client.
fn upstream_message(error: &Error) -> Option<&str> {
    if let Error::Api(api) = error {
        Some(api.message())
    } else if let Error::Forbidden { message } = error {
        Some(message)
    } else {
        None
    }
}

/// The text of each cause below `error` that is safe to print.
///
/// Only configuration and local I/O failures qualify: a transport cause
/// quotes the request URL and a decoding cause quotes the response.
fn safe_causes(error: &Error) -> Vec<String> {
    let mut causes = Vec::new();
    if !matches!(error, Error::Config(_) | Error::Io(_)) {
        return causes;
    }
    let mut cause = error.source();
    while let Some(current) = cause {
        causes.push(current.to_string());
        cause = current.source();
    }
    causes
}

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        Self::runtime(error.to_string())
    }
}

impl From<serde_json::Error> for CliError {
    fn from(_error: serde_json::Error) -> Self {
        // The serializer's message can quote the value it failed on.
        Self::runtime("the result could not be serialized for output")
    }
}

impl From<profilarr_catalog::Failure> for CliError {
    fn from(failure: profilarr_catalog::Failure) -> Self {
        match failure {
            profilarr_catalog::Failure::Profilarr(error) => error.into(),
            profilarr_catalog::Failure::Serialize(error) => error.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::ExitCode;
    use std::time::Duration;

    use profilarr_core::models::JobId;
    use profilarr_core::{ConfigError, Error};

    use super::CliError;

    fn text(error: &CliError) -> String {
        error.to_string()
    }

    #[test]
    fn each_kind_has_its_exit_code() {
        for (error, code) in [
            (CliError::usage("u"), 2),
            (CliError::runtime("r"), 1),
            (CliError::check_failed("c"), 3),
            (CliError::job_queued(4), 4),
        ] {
            assert_eq!(error.exit_code(), ExitCode::from(code));
        }
    }

    #[test]
    fn invalid_input_is_a_usage_error_and_a_job_timeout_is_queued() {
        let input = CliError::from(Error::InvalidInput {
            field: "update",
            message: "at least one field must be provided".to_owned(),
        });
        assert!(matches!(input, CliError::Usage(_)));
        let job_id = JobId::try_from(9).unwrap();
        let timeout = CliError::from(Error::JobTimedOut {
            job_id,
            timeout: Duration::from_secs(2),
        });
        assert!(matches!(timeout, CliError::Queued(_)));
        assert_eq!(
            text(&timeout),
            "timed out waiting 2s for job 9\n  check it with `profilarr jobs get 9`"
        );
        assert!(matches!(
            CliError::from(Error::Authentication),
            CliError::Runtime(_)
        ));
    }

    #[test]
    fn a_forbidden_message_already_in_the_headline_is_not_repeated() {
        let error = CliError::from(Error::Forbidden {
            message: "the API key does not have access to this permission area".to_owned(),
        });
        assert_eq!(
            text(&error),
            "permission denied (403): the API key does not have access to this permission area"
        );
        let upstream = CliError::from(Error::Forbidden {
            message: "no\nread access".to_owned(),
        });
        assert_eq!(
            text(&upstream),
            "permission denied (403): the API key does not have access to this permission area: no read access"
        );
    }

    #[test]
    fn a_config_cause_is_printed_once_on_its_own_line() {
        let source = std::io::Error::new(std::io::ErrorKind::NotFound, "gone away");
        let error = CliError::from(Error::Config(ConfigError::Read {
            path: "/c.toml".into(),
            source,
        }));
        assert_eq!(
            text(&error),
            "failed to read /c.toml: entity not found\n  gone away"
        );
    }

    #[test]
    fn a_note_already_contained_above_is_dropped() {
        let error = CliError::runtime("request timed out")
            .note("timed out")
            .note("check first");
        assert_eq!(text(&error), "request timed out\n  check first");
    }
}
