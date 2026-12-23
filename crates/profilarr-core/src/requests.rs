//! Builds the [`WireRequest`](crate::wire::WireRequest) of every typed
//! operation with pure functions, one module per API domain.

pub(crate) mod announcements;
pub(crate) mod arr;
pub(crate) mod backups;
pub(crate) mod databases;
pub(crate) mod jobs;
pub(crate) mod system;
