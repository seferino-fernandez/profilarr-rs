//! Exercises `profilarr-core` through its public API.

#![expect(
    clippy::unwrap_used,
    reason = "unwrap is appropriate in integration test assertions"
)]

mod client_api;
mod common;
mod endpoints;
mod job_wait;
mod request_tracing;
mod transport;
