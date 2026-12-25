//! The MCP face of an operation: its JSON arguments and the shape of its
//! tool result.

mod compact;
mod items;
mod openapi;
mod operation;
mod verbose;

pub use compact::{
    Compact, CompactAnnouncement, CompactAnnouncementDetail, CompactArrInstance, CompactBackup,
    CompactDatabase, CompactJob, CompactJobRun, CompactStatus, CompactStatusArr,
    CompactStatusArrDrift, CompactStatusDatabase, Shaped,
};
pub use items::Items;
pub use openapi::OpenApiSummary;
pub use operation::McpOperation;
pub(crate) use operation::unshaped;
pub use verbose::{Verbose, VerboseArgs};

#[cfg(test)]
mod tests;
