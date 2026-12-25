//! What individual operations do beyond sending their request: polling
//! defaults and outputs they build themselves.

use std::assert_matches;
use std::time::Duration;

use profilarr_core::models::JobId;
use profilarr_core::testing::{Canned, InMemory, StatusCode};
use profilarr_core::{Error, JobWaitOptions, Method, ProfilarrClient, SecretString};
use serde_json::json;

use crate::Operation;
use crate::ops::databases::{DatabaseParams, Delete};
use crate::ops::jobs::WaitParams;
use crate::ops::{NoParams, system};

/// A client answered by `upstream`.
pub(super) fn client(upstream: &InMemory) -> ProfilarrClient {
    ProfilarrClient::builder()
        .api_key(SecretString::from("test-key"))
        .transport(upstream.clone())
        .build()
        .unwrap()
}

#[tokio::test]
async fn openapi_reports_a_document_that_is_not_json() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::GET,
        "/api/v1/openapi.json",
        Canned::status(StatusCode::OK).with_body("<html>sentinel</html>"),
    );
    assert_matches!(
        system::Openapi::call(&client(&upstream), NoParams {}).await,
        Err(Error::Deserialization {
            endpoint: "/api/v1/openapi.json",
            ..
        })
    );
}

#[tokio::test]
async fn database_delete_reports_the_unlinked_id() {
    let upstream = InMemory::new();
    upstream.respond(
        Method::DELETE,
        "/api/v1/databases/{id}",
        Canned::status(StatusCode::NO_CONTENT),
    );
    let id = 7.try_into().unwrap();
    let output = Delete::call(&client(&upstream), DatabaseParams { id })
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(output).unwrap(),
        json!({"id": 7, "deleted": true})
    );
}

/// Checks that `options`, given an optional poll interval and timeout in
/// seconds, takes core's default for each one left out.
pub(super) fn assert_unset_values_inherit(
    options: impl Fn(Option<u64>, Option<u64>) -> JobWaitOptions,
) {
    let defaults = JobWaitOptions::default();
    for poll_interval in [None, Some(7)] {
        for timeout in [None, Some(19)] {
            let options = options(poll_interval, timeout);
            assert_eq!(
                options.poll_interval(),
                poll_interval.map_or(defaults.poll_interval(), Duration::from_secs)
            );
            assert_eq!(
                options.timeout(),
                timeout.map_or(defaults.timeout(), Duration::from_secs)
            );
        }
    }
}

#[test]
fn job_wait_inherits_each_unset_polling_default() {
    let id = JobId::try_from(44).unwrap();
    assert_unset_values_inherit(|poll_interval, timeout| {
        let params = WaitParams {
            id,
            poll_interval,
            timeout,
        };
        params.options().unwrap()
    });
}

#[test]
fn job_wait_rejects_a_zero_polling_option() {
    let params = |poll_interval, timeout| WaitParams {
        id: JobId::try_from(44).unwrap(),
        poll_interval,
        timeout,
    };
    assert_matches!(
        params(Some(0), None).options(),
        Err(Error::InvalidInput {
            field: "poll_interval",
            ..
        })
    );
    assert_matches!(
        params(None, Some(0)).options(),
        Err(Error::InvalidInput {
            field: "timeout",
            ..
        })
    );
}
