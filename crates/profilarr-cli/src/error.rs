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
    /// Ctrl-C stopped the run. Exits 130, as a shell reports it.
    #[error("{0}")]
    Interrupted(Report),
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

    /// The run queued job `job_id` and stopped waiting for it because of
    /// `error`, so whether the job finished is not known.
    pub(crate) fn job_unsettled(job_id: impl fmt::Display, error: &Error) -> Self {
        Self::Queued(Report::from(error)).note(may_still_run(job_id))
    }

    /// Ctrl-C ended the wait for job `job_id`, which the run had queued.
    pub(crate) fn wait_interrupted(job_id: impl fmt::Display) -> Self {
        Self::Interrupted(Report::new("interrupted")).note(may_still_run(job_id))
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
            Self::Interrupted(_) => ExitCode::from(130),
        }
    }

    const fn report_mut(&mut self) -> &mut Report {
        match self {
            Self::Usage(report)
            | Self::Runtime(report)
            | Self::CheckFailed(report)
            | Self::Queued(report)
            | Self::Interrupted(report) => report,
        }
    }
}

fn may_still_run(job_id: impl fmt::Display) -> String {
    format!("job {job_id} may still be running; follow it with `profilarr jobs wait {job_id}`")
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

/// A configuration or local I/O failure lists each cause below its headline;
/// the public message of any other error already names its cause.
impl From<&Error> for Report {
    fn from(error: &Error) -> Self {
        if !matches!(error, Error::Config(_) | Error::Io(_)) {
            return Self::new(error.public_message());
        }
        let mut report = Self::new(error.to_string());
        let mut cause = error.source();
        while let Some(current) = cause {
            report.push(&current.to_string());
            cause = current.source();
        }
        report
    }
}

impl From<Error> for CliError {
    fn from(error: Error) -> Self {
        if let Error::Io(cause) = &error
            && cause.kind() == io::ErrorKind::Interrupted
        {
            return Self::Interrupted(Report::new(cause.to_string()));
        }
        let mut report = Report::from(&error);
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

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        Self::runtime(error.to_string())
    }
}

impl From<serde_json::Error> for CliError {
    fn from(error: serde_json::Error) -> Self {
        Self::runtime(format!("the result could not be serialized: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use std::assert_matches;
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
    fn invalid_input_is_a_usage_error() {
        let input = CliError::from(Error::InvalidInput {
            field: "update",
            message: "at least one field must be provided".to_owned(),
        });
        assert_matches!(input, CliError::Usage(_));
    }

    #[test]
    fn a_rejected_key_is_a_runtime_error() {
        assert_matches!(CliError::from(Error::ApiKeyExpired), CliError::Runtime(_));
    }

    #[test]
    fn a_job_timeout_is_queued_work_and_says_how_to_check_it() {
        let job_id = JobId::try_from(9).unwrap();
        let timeout = CliError::from(Error::JobTimedOut {
            job_id,
            timeout: Duration::from_secs(2),
        });
        assert_matches!(timeout, CliError::Queued(_));
        assert_eq!(
            text(&timeout),
            "timed out waiting 2s for job 9\n  check it with `profilarr jobs get 9`"
        );
    }

    #[test]
    fn text_from_profilarr_cannot_start_a_new_line() {
        let error = CliError::from(Error::Forbidden {
            message: "no\nread access".to_owned(),
        });
        assert_eq!(text(&error), "permission denied (403): no read access");
    }

    #[test]
    fn a_config_cause_is_printed_once_on_its_own_line() {
        let source = std::io::Error::new(std::io::ErrorKind::NotFound, "gone away");
        let error = CliError::from(Error::Config(ConfigError::Read {
            path: "/c.toml".into(),
            source,
        }));
        assert_eq!(text(&error), "failed to read /c.toml\n  gone away");
    }

    #[test]
    fn a_local_file_failure_is_printed_below_its_kind() {
        let error = CliError::from(Error::Io(std::io::Error::other("disk gone")));
        assert_eq!(text(&error), "I/O error\n  disk gone");
    }

    #[test]
    fn a_note_already_contained_above_is_dropped() {
        let error = CliError::runtime("request timed out")
            .note("timed out")
            .note("check first");
        assert_eq!(text(&error), "request timed out\n  check first");
    }
}
