//! Commands that need no server, and the confirmation gate.

pub(crate) mod completions;
mod confirm;
pub(crate) mod man;

pub(crate) use confirm::confirm;
