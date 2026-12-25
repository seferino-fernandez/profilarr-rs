//! Exercises `profilarr-core` through its public API.

#![expect(
    clippy::unwrap_used,
    reason = "clippy.toml allows unwrap only inside test functions, and the helpers they share unwrap too"
)]

mod client_api;
mod common;
mod endpoints;
mod job_wait;
mod request_tracing;
mod transport;
