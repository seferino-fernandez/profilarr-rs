//! [`visit`]: the one ordered list of operations.

use crate::ops::{announcements, arr, backups, databases, jobs, system};
use crate::{Operation, Visitor};

/// An operation the MCP server exposes; with the `mcp` feature off, every
/// operation qualifies, so [`both`] needs no feature switch of its own.
#[cfg(feature = "mcp")]
trait McpEntry: crate::mcp::McpOperation {}
#[cfg(feature = "mcp")]
impl<T: crate::mcp::McpOperation> McpEntry for T {}
#[cfg(not(feature = "mcp"))]
trait McpEntry {}
#[cfg(not(feature = "mcp"))]
impl<T> McpEntry for T {}

/// An operation the CLI runs; with the `cli` feature off, every operation
/// qualifies.
#[cfg(feature = "cli")]
trait CliEntry: crate::cli::CliOperation {}
#[cfg(feature = "cli")]
impl<T: crate::cli::CliOperation> CliEntry for T {}
#[cfg(not(feature = "cli"))]
trait CliEntry {}
#[cfg(not(feature = "cli"))]
impl<T> CliEntry for T {}

/// Visits an operation that is both a CLI command and an MCP tool.
fn both<O: Operation + CliEntry + McpEntry>(visitor: &mut impl Visitor) {
    visitor.operation::<O>();
    #[cfg(feature = "cli")]
    visitor.cli::<O>();
    #[cfg(feature = "mcp")]
    visitor.mcp::<O>();
}

/// Visits an operation that is only a CLI command.
fn cli_only<O: Operation + CliEntry>(visitor: &mut impl Visitor) {
    visitor.operation::<O>();
    #[cfg(feature = "cli")]
    visitor.cli::<O>();
}

/// Walks the whole catalogue, handing every operation to `visitor`.
///
/// Operations arrive group by group, in CLI help order. Each one reaches
/// [`Visitor::operation`], then `Visitor::cli` with the `cli` feature;
/// `Visitor::mcp`, with the `mcp` feature, is called only for an operation
/// that is also an MCP tool.
///
/// # Examples
///
/// ```
/// use profilarr_catalog::{Operation, Visitor, visit};
///
/// struct Names(Vec<&'static str>);
///
/// impl Visitor for Names {
///     fn operation<O: Operation>(&mut self) {
///         self.0.push(O::SPEC.name);
///     }
/// }
///
/// let mut names = Names(Vec::new());
/// visit(&mut names);
/// assert_eq!(names.0.first(), Some(&"get_health"));
/// ```
pub fn visit(visitor: &mut impl Visitor) {
    both::<system::Health>(visitor);
    both::<system::Status>(visitor);
    both::<system::Openapi>(visitor);
    both::<arr::List>(visitor);
    both::<databases::List>(visitor);
    both::<databases::Get>(visitor);
    both::<databases::Create>(visitor);
    both::<databases::Update>(visitor);
    both::<databases::Delete>(visitor);
    both::<databases::Sync>(visitor);
    both::<jobs::Get>(visitor);
    cli_only::<jobs::Wait>(visitor);
    both::<backups::List>(visitor);
    both::<backups::Create>(visitor);
    #[cfg(feature = "cli")]
    cli_only::<backups::Download>(visitor);
    #[cfg(feature = "cli")]
    cli_only::<backups::Upload>(visitor);
    both::<backups::Delete>(visitor);
    both::<backups::Settings>(visitor);
    both::<backups::UpdateSettings>(visitor);
    both::<announcements::List>(visitor);
    both::<announcements::Get>(visitor);
}
