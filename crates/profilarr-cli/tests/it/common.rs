//! Fixtures and in-process runs shared by CLI integration tests.

mod fixtures;
pub(crate) mod http;
mod run;

pub(crate) use fixtures::{fixture, fixture_with};
pub(crate) use run::{Ran, argv, client, env, isolated_env, run, run_env, run_failing};
