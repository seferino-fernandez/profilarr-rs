//! Pins how [`Jobs::wait`](profilarr_core::Jobs::wait) polls against its
//! deadline, on a paused clock.

use std::time::Duration;

use profilarr_core::testing::{Canned, InMemory};
use profilarr_core::{Error, JobWaitOptions, Method};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::common::{client, fixture, job_id};

/// Answers every job request with `status` after `delay`, and returns the
/// wait's result and how long it took.
async fn wait_for(
    status: &str,
    delay: Duration,
    options: JobWaitOptions,
) -> (
    InMemory,
    profilarr_core::Result<profilarr_core::models::JobResponse>,
    Duration,
) {
    let upstream = InMemory::new();
    let mut job = fixture("get_job.queued");
    *job.pointer_mut("/status").unwrap() = json!(status);
    upstream.respond(
        Method::GET,
        "/api/v1/jobs/{id}",
        Canned::json(&job).with_delay(delay),
    );
    let started = Instant::now();
    let result = client(&upstream).jobs().wait(job_id(45), options).await;
    (upstream, result, started.elapsed())
}

fn assert_timed_out(error: &Error, options: JobWaitOptions) {
    assert!(
        matches!(
            error,
            Error::JobTimedOut { job_id: id, timeout } if *id == job_id(45) && *timeout == options.timeout()
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_failed_job_says_why_from_the_first_text_that_is_not_blank() {
    for (result, expected) in [
        (
            json!({"error": "disk full", "output": "partial"}),
            "disk full",
        ),
        (json!({"error": " ", "output": "partial"}), "partial"),
        (json!({"error": null, "output": "partial"}), "partial"),
        (
            json!({"error": "", "output": ""}),
            "Profilarr did not provide failure details",
        ),
        (Value::Null, "Profilarr did not provide failure details"),
    ] {
        let upstream = InMemory::new();
        let mut job = fixture("get_job.failed");
        if let Some(texts) = result.as_object() {
            for (key, text) in texts {
                job["result"][key] = text.clone();
            }
        } else {
            job["result"] = Value::Null;
        }
        upstream.respond(Method::GET, "/api/v1/jobs/{id}", Canned::json(&job));

        let error = client(&upstream)
            .jobs()
            .wait(job_id(45), JobWaitOptions::default())
            .await
            .unwrap_err();

        assert_eq!(
            error.to_string(),
            format!("job 45 failed: {expected}"),
            "{job}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn wait_times_out_during_slow_poll() {
    let options = JobWaitOptions::new(Duration::from_secs(2), Duration::from_secs(10)).unwrap();

    let (upstream, result, elapsed) = wait_for("running", Duration::from_secs(60), options).await;

    assert_timed_out(&result.unwrap_err(), options);
    assert_eq!(elapsed, options.timeout());
    assert_eq!(upstream.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn wait_times_out_between_polls() {
    let options = JobWaitOptions::new(Duration::from_secs(20), Duration::from_secs(10)).unwrap();

    let (upstream, result, elapsed) = wait_for("running", Duration::ZERO, options).await;

    assert_timed_out(&result.unwrap_err(), options);
    assert_eq!(elapsed, options.timeout());
    assert_eq!(upstream.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn wait_succeeds_just_before_deadline() {
    let options = JobWaitOptions::new(Duration::from_secs(2), Duration::from_secs(10)).unwrap();

    let (upstream, result, elapsed) = wait_for("success", Duration::from_secs(9), options).await;

    assert_eq!(result.unwrap().id, Some(job_id(45)));
    assert_eq!(elapsed, Duration::from_secs(9));
    assert_eq!(upstream.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn wait_keeps_polling_an_unknown_status_until_the_deadline() {
    let options = JobWaitOptions::new(Duration::from_secs(3), Duration::from_secs(10)).unwrap();

    let (upstream, result, elapsed) = wait_for("paused", Duration::ZERO, options).await;

    assert_timed_out(&result.unwrap_err(), options);
    assert_eq!(elapsed, options.timeout());
    // Polls at 0, 3, 6 and 9 seconds, then the deadline passes mid-sleep.
    assert_eq!(upstream.requests().len(), 4);
}
