//! The operations, one module per API area.
//!
//! Each operation is a unit type implementing [`Operation`](crate::Operation)
//! with its parameters and output.

pub mod announcements;
pub mod arr;
#[cfg(feature = "cli")]
mod backup_files;
pub mod backups;
pub mod databases;
pub mod jobs;
mod no_params;
pub mod system;

pub use no_params::NoParams;
