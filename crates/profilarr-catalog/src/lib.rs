#![doc = include_str!("../README.md")]

#[cfg(feature = "cli")]
mod atomic_file;
#[cfg(feature = "cli")]
pub mod cli;
mod macros;
#[cfg(feature = "mcp")]
pub mod mcp;
mod operation;
pub mod ops;
mod spec;
mod view;
mod visit;

pub use operation::{Failure, Operation, Visitor};
#[cfg(feature = "mcp")]
pub use spec::McpFace;
pub use spec::{Adapters, Policy, Spec};
#[cfg(feature = "cli")]
pub use spec::{CliFace, Shortcut};
pub use view::{Column, View};
pub use visit::visit;

#[cfg(test)]
mod tests;
