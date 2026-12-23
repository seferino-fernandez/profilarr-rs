//! Exercises the `profilarr-mcp` server in process and as a binary.

#![expect(
    clippy::unwrap_used,
    reason = "unwrap is appropriate in integration test assertions"
)]
#![expect(
    clippy::panic,
    reason = "a harness helper fails its test by panicking with the response it got"
)]
#![expect(
    clippy::indexing_slicing,
    reason = "harness helpers index JSON-RPC messages, where a missing member is null"
)]

mod cli;
mod common;
mod confirmation;
mod coverage;
mod envelopes;
mod errors;
mod inventory;
mod keyless;
mod params;
mod pipeline;
mod surface;
mod tools;
mod views;
