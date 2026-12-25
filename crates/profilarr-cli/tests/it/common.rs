//! Fixtures and in-process runs shared by CLI integration tests.

mod fixtures;
pub(crate) mod http;
mod run;

use std::collections::BTreeSet;

pub(crate) use fixtures::{fixture, fixture_with};
pub(crate) use run::{
    Ran, argv, client, env, isolated_env, run, run_env, run_failing, run_with_stdin,
};

/// Every `group leaf` path below a top-level group.
pub(crate) fn cli_leaves() -> BTreeSet<String> {
    let mut leaves = BTreeSet::new();
    for group in profilarr_cli::command().get_subcommands() {
        for leaf in group.get_subcommands() {
            assert!(
                leaf.get_subcommands().next().is_none(),
                "{} {} nests below a leaf",
                group.get_name(),
                leaf.get_name()
            );
            leaves.insert(format!("{} {}", group.get_name(), leaf.get_name()));
        }
    }
    leaves
}
