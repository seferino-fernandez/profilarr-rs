//! Provides asynchronous job reads and polling through [`Jobs`].

use std::sync::Arc;
use std::time::Duration;

use crate::models::{JobId, JobReport, JobResponse, JobStatus};
use crate::requests::jobs as requests;
use crate::transport::Transport;
use crate::{Error, Result};

/// Defines the polling policy for an asynchronous Profilarr job.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JobWaitOptions {
    poll_interval: Duration,
    timeout: Duration,
}

impl JobWaitOptions {
    /// Creates a validated polling policy.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use profilarr_core::JobWaitOptions;
    ///
    /// # fn main() -> Result<(), profilarr_core::Error> {
    /// let options = JobWaitOptions::new(
    ///     Duration::from_millis(500),
    ///     Duration::from_secs(30),
    /// )?;
    ///
    /// assert_eq!(options.poll_interval(), Duration::from_millis(500));
    /// assert_eq!(options.timeout(), Duration::from_secs(30));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] when `poll_interval` or `timeout` is
    /// zero.
    pub fn new(poll_interval: Duration, timeout: Duration) -> Result<Self> {
        if poll_interval.is_zero() {
            return Err(Error::InvalidInput {
                field: "poll_interval",
                message: "must be greater than zero".to_string(),
            });
        }
        if timeout.is_zero() {
            return Err(Error::InvalidInput {
                field: "timeout",
                message: "must be greater than zero".to_string(),
            });
        }
        Ok(Self {
            poll_interval,
            timeout,
        })
    }

    /// Returns the delay between status requests.
    #[must_use]
    pub const fn poll_interval(self) -> Duration {
        self.poll_interval
    }

    /// Returns the overall polling deadline.
    #[must_use]
    pub const fn timeout(self) -> Duration {
        self.timeout
    }
}

impl Default for JobWaitOptions {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_secs(2),
            timeout: Duration::from_secs(300),
        }
    }
}

/// Provides asynchronous job reads and polling.
#[derive(Clone, Copy, Debug)]
pub struct Jobs<'a> {
    transport: &'a Arc<Transport>,
}

impl<'a> Jobs<'a> {
    pub(crate) const fn new(transport: &'a Arc<Transport>) -> Self {
        Self { transport }
    }

    /// Fetches one queued or completed job as a [`JobReport`].
    ///
    /// `GET /api/v1/jobs/{id}`
    ///
    /// # Errors
    ///
    /// Returns the [shared request errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops the job request
    /// without changing the upstream job.
    pub async fn get(&self, id: JobId) -> Result<JobReport> {
        self.transport
            .request(requests::get(id)?)?
            .not_found("job", &id.to_string())
            .send()
            .await?
            .json::<JobResponse>()
            .await
            .map(JobReport::from)
    }

    /// Polls until a job succeeds and returns its [`JobReport`], or reaches an
    /// explicit failure condition.
    ///
    /// The timeout covers requests and delays from the start of this call. A
    /// status this client does not recognize counts as still in progress, so
    /// polling continues until the job settles or the timeout expires.
    ///
    /// # Examples
    ///
    /// A timed-out wait leaves the job running upstream, so it is not a
    /// reason to queue the work again:
    ///
    /// ```no_run
    /// use std::time::Duration;
    ///
    /// use profilarr_core::{Error, JobWaitOptions, ProfilarrClient, SecretString};
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<(), Error> {
    /// let client = ProfilarrClient::builder()
    ///     .api_key(SecretString::from("profilarr-api-key"))
    ///     .build()?;
    /// let queued = client.backups().create().await?;
    /// let Some(job_id) = queued.job_id else {
    ///     return Ok(());
    /// };
    ///
    /// let options = JobWaitOptions::new(Duration::from_secs(2), Duration::from_secs(120))?;
    /// match client.jobs().wait(job_id, options).await {
    ///     Ok(report) => println!("job {job_id} is {}", report.queue_status),
    ///     Err(Error::JobTimedOut { .. }) => println!("job {job_id} did not finish in time"),
    ///     Err(error) => return Err(error),
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::JobTimedOut`] when the polling deadline expires,
    /// [`Error::JobFailed`] when Profilarr reports failure, or
    /// [`Error::JobCancelled`] when Profilarr reports cancellation. A failed
    /// polling request returns one of the [shared request
    /// errors](crate::Error#shared-request-errors).
    ///
    /// # Cancel safety
    ///
    /// This method is cancel safe. Dropping the future stops local polling but
    /// does not cancel the upstream job.
    pub async fn wait(&self, id: JobId, options: JobWaitOptions) -> Result<JobReport> {
        let poll_loop = async {
            loop {
                let job = self.get(id).await?;
                match job.queue_status {
                    JobStatus::Success => return Ok(job),
                    JobStatus::Failed => {
                        let message = job
                            .latest_run
                            .as_ref()
                            .and_then(|result| result.error.as_deref().or(result.output.as_deref()))
                            .map_or_else(
                                || "Profilarr did not provide failure details".to_string(),
                                |text| self.transport.redact(text).into_owned(),
                            );
                        return Err(Error::JobFailed {
                            job_id: id,
                            message,
                        });
                    }
                    JobStatus::Cancelled => return Err(Error::JobCancelled { job_id: id }),
                    JobStatus::Queued | JobStatus::Running | JobStatus::Other(_) => {}
                }

                tokio::time::sleep(options.poll_interval).await;
            }
        };
        tokio::time::timeout(options.timeout, poll_loop)
            .await
            .map_err(|_elapsed| Error::JobTimedOut {
                job_id: id,
                timeout: options.timeout,
            })?
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::JobWaitOptions;

    #[test]
    fn wait_options_require_positive_durations() {
        JobWaitOptions::new(Duration::ZERO, Duration::from_secs(1)).unwrap_err();
        JobWaitOptions::new(Duration::from_secs(1), Duration::ZERO).unwrap_err();
    }

    #[test]
    fn wait_options_default_to_operator_policy() {
        let options = JobWaitOptions::default();
        assert_eq!(options.poll_interval(), Duration::from_secs(2));
        assert_eq!(options.timeout(), Duration::from_secs(300));
    }
}
