//! Catalogue-wide checks: the operation inventory, the safety classes, and
//! the exact request every operation sends.

#[cfg(feature = "cli")]
mod cli;
#[cfg(all(feature = "cli", feature = "mcp"))]
mod inventory;
#[cfg(feature = "mcp")]
mod mcp;
mod operations;
mod rows;
mod spec_rules;
mod specs;
mod table;
#[cfg(feature = "cli")]
mod transfer;
