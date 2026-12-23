//! The `verbose` argument of tools that return a compact view.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::ops::NoParams;

/// The arguments of a tool without parameters that returns a compact view
/// unless asked for the full model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerboseArgs {
    /// Return the full model instead of the compact view.
    #[serde(default)]
    pub verbose: bool,
}

/// Arguments that carry an operation's parameters and the `verbose` choice.
pub trait Verbose {
    /// The operation parameters the arguments carry.
    type Params;

    /// Splits the arguments into the parameters and whether the full model
    /// is wanted.
    fn split(self) -> (Self::Params, bool);
}

impl Verbose for VerboseArgs {
    type Params = NoParams;

    fn split(self) -> (Self::Params, bool) {
        (NoParams {}, self.verbose)
    }
}
