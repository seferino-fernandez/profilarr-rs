//! Asynchronous queue entries, execution results, and operator-facing reports.
//!
//! [`JobResponse`] preserves the queue state returned by Profilarr and embeds
//! its latest [`JobRunResult`]. The job handles return [`JobReport`] to keep a
//! scheduled queue entry distinct from the result of its previous run.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::JobId;
use super::wire_enum::wire_enum;

wire_enum! {
    open
    /// Describes the current lifecycle state of a Profilarr queue entry.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum JobStatus {
        /// Waits for the first or next execution.
        #[default]
        Queued => "queued",
        /// Runs the job handler.
        Running => "running",
        /// Finishes the queue entry after a successful execution.
        Success => "success",
        /// Finishes the queue entry after a failed execution.
        Failed => "failed",
        /// Finishes the queue entry after cancellation.
        Cancelled => "cancelled",
    }
}

wire_enum! {
    open
    /// Identifies what caused Profilarr to enqueue a job.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum JobSource {
        /// Records an explicit operator request.
        #[default]
        Manual => "manual",
        /// Records a scheduler-triggered execution.
        Schedule => "schedule",
        /// Records an internal Profilarr action.
        System => "system",
    }
}

wire_enum! {
    open
    /// Describes the outcome of one execution of a queue entry.
    #[derive(Debug, Clone, Default, Eq, PartialEq, Hash)]
    pub enum JobRunStatus {
        /// Indicates that the handler completed successfully.
        #[default]
        Success => "success",
        /// Indicates that the handler failed.
        Failure => "failure",
        /// Indicates that the handler skipped execution without running its work.
        Skipped => "skipped",
        /// Indicates that execution was cancelled before completion.
        Cancelled => "cancelled",
    }
}

/// Captures the latest completed execution of a queue entry.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JobRunResult {
    /// Records how the execution completed.
    pub status: JobRunStatus,
    /// Contains human-readable handler output when the handler produced any.
    pub output: Option<String>,
    /// Contains the failure message when execution failed with context.
    pub error: Option<String>,
    /// Measures execution time in milliseconds.
    pub duration_ms: i64,
}

/// Describes a reusable Profilarr queue entry and its latest execution.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JobResponse {
    /// Identifies the queue entry for polling and cancellation.
    pub id: Option<JobId>,
    /// Names the backend operation, such as `backup.create` or `arr.sync`.
    pub job_type: String,
    /// Records the queue entry's current lifecycle state.
    pub status: JobStatus,
    /// Records what caused the job to be enqueued.
    pub source: JobSource,
    /// Records when Profilarr created the queue entry.
    #[serde(with = "crate::models::timestamp")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub created_at: Timestamp,
    /// Records when execution started, or remains absent while queued.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub started_at: Option<Timestamp>,
    /// Records when execution finished, or remains absent before completion.
    #[serde(default, with = "crate::models::timestamp::option")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub finished_at: Option<Timestamp>,
    /// Holds the latest completed execution, or remains absent before the first run.
    pub result: Option<JobRunResult>,
}

/// Separates a reusable queue entry's current state from its latest completed run.
///
/// Scheduled jobs return to [`JobStatus::Queued`] after each run. Conversion
/// from [`JobResponse`] preserves [`JobResponse::status`] as
/// [`Self::queue_status`] and [`JobResponse::result`] as [`Self::latest_run`],
/// preventing a completed run from being mistaken for the next scheduled
/// execution.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JobReport {
    /// Identifies the queue entry for polling and cancellation.
    pub id: Option<JobId>,
    /// Names the backend operation, such as `backup.create` or `arr.sync`.
    pub job_type: String,
    /// Records the reusable queue entry's current lifecycle state.
    pub queue_status: JobStatus,
    /// Records what caused the job to be enqueued.
    pub source: JobSource,
    /// Records when Profilarr created the queue entry.
    #[serde(serialize_with = "crate::models::timestamp::serialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "String", extend("format" = "date-time"))
    )]
    pub created_at: Timestamp,
    /// Records when the active execution started, or remains absent while queued.
    #[serde(serialize_with = "crate::models::timestamp::option::serialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub started_at: Option<Timestamp>,
    /// Records when the latest execution finished, or remains absent before completion.
    #[serde(serialize_with = "crate::models::timestamp::option::serialize")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub finished_at: Option<Timestamp>,
    /// Preserves the latest completed run independently of the next queue state.
    pub latest_run: Option<JobRunResult>,
}

impl From<JobResponse> for JobReport {
    fn from(job: JobResponse) -> Self {
        Self {
            id: job.id,
            job_type: job.job_type,
            queue_status: job.status,
            source: job.source,
            created_at: job.created_at,
            started_at: job.started_at,
            finished_at: job.finished_at,
            latest_run: job.result,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{JobId, JobResponse, JobRunStatus, JobSource, JobStatus};
    use crate::Error;

    #[test]
    fn unknown_job_enums_round_trip_their_raw_values() {
        let job: JobResponse = serde_json::from_value(json!({
            "id": 45,
            "jobType": "backup.create",
            "status": "paused",
            "source": "webhook",
            "createdAt": "2026-07-21T12:00:00Z",
            "result": {"status": "retrying", "durationMs": 5}
        }))
        .unwrap();
        assert_eq!(job.status, JobStatus::Other("paused".into()));
        assert_eq!(job.source, JobSource::Other("webhook".into()));
        let result = job.result.clone().unwrap();
        assert_eq!(result.status, JobRunStatus::Other("retrying".into()));
        let wire = serde_json::to_value(&job).unwrap();
        assert_eq!(wire["status"], "paused");
        assert_eq!(wire["source"], "webhook");
        assert_eq!(wire["result"]["status"], "retrying");
    }

    #[test]
    fn job_times_read_every_emitted_spelling_and_omit_absent_ones() {
        let job: JobResponse = serde_json::from_value(json!({
            "id": 45,
            "jobType": "backup.create",
            "status": "success",
            "source": "manual",
            "createdAt": "2026-07-21T12:00:00Z",
            "startedAt": "2026-07-21T12:00:01.250Z",
            "finishedAt": null,
            "result": null
        }))
        .unwrap();
        assert_eq!(
            serde_json::to_value(&job).unwrap(),
            json!({
                "id": 45,
                "jobType": "backup.create",
                "status": "success",
                "source": "manual",
                "createdAt": "2026-07-21T12:00:00Z",
                "startedAt": "2026-07-21T12:00:01.250Z"
            })
        );
    }

    #[test]
    fn job_source_displays_its_lowercase_name() {
        assert_eq!(JobSource::Manual.to_string(), "manual");
        assert_eq!(JobSource::Schedule.to_string(), "schedule");
        assert_eq!(JobSource::System.to_string(), "system");
    }

    #[test]
    fn job_run_status_displays_its_lowercase_name() {
        assert_eq!(JobRunStatus::Success.to_string(), "success");
        assert_eq!(JobRunStatus::Failure.to_string(), "failure");
        assert_eq!(JobRunStatus::Skipped.to_string(), "skipped");
        assert_eq!(JobRunStatus::Cancelled.to_string(), "cancelled");
    }

    #[test]
    fn job_id_rejects_zero_and_negative_values() {
        for value in [0, -1, i64::MIN] {
            assert!(matches!(
                JobId::try_from(value),
                Err(Error::InvalidInput {
                    field: "job id",
                    ..
                })
            ));
            assert!(matches!(
                value.to_string().parse::<JobId>(),
                Err(Error::InvalidInput {
                    field: "job id",
                    ..
                })
            ));
            serde_json::from_value::<JobId>(serde_json::json!(value)).unwrap_err();
        }
        for value in ["", "abc", "1.5", "+-1"] {
            let error = value.parse::<JobId>().unwrap_err();
            assert!(error.to_string().contains(&format!("{value:?}")));
        }
    }

    #[test]
    fn job_id_round_trips_as_a_plain_integer() {
        for value in [1, 45, i64::MAX] {
            let id = JobId::try_from(value).unwrap();
            assert_eq!(id.get(), value.unsigned_abs());
            assert_eq!(id.to_string(), value.to_string());
            assert_eq!(id.to_string().parse::<JobId>().unwrap(), id);
            let wire = serde_json::to_value(id).unwrap();
            assert_eq!(wire, serde_json::json!(value));
            assert_eq!(serde_json::from_value::<JobId>(wire).unwrap(), id);
        }
    }

    #[cfg(feature = "schema")]
    #[test]
    fn job_id_schema_is_a_positive_integer() {
        use schemars::JsonSchema;

        let schema = serde_json::to_value(schemars::schema_for!(JobId)).unwrap();
        assert_eq!(schema["type"], "integer");
        assert_eq!(schema["minimum"], 1);
        assert_eq!(JobId::schema_name(), "JobId");
        // Inlined into each containing model instead of referenced from `$defs`.
        let report = serde_json::to_value(schemars::schema_for!(super::JobReport)).unwrap();
        assert_eq!(
            report["properties"]["id"]["type"],
            serde_json::json!(["integer", "null"])
        );
        assert_eq!(report["properties"]["id"]["minimum"], 1);
    }
}
