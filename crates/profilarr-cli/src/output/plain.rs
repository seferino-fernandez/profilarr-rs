//! The look unit tests render with.

use super::{Look, TableWidth};

/// Plain, unbounded output.
pub(crate) const PLAIN: Look = Look {
    width: TableWidth::Unbounded,
    colour: false,
};
