//! What both adapters know about one operation: its names, its safety
//! policy, its default view and its CLI and MCP faces.

use crate::View;

/// Everything the adapters share about one operation.
#[derive(Debug, Clone, Copy)]
pub struct Spec {
    /// Snake-case operation name, unique across the catalogue, such as
    /// `delete_database`.
    pub name: &'static str,
    /// Sentence-case title.
    pub title: &'static str,
    /// One-line summary of what the operation does.
    pub about: &'static str,
    /// Longer help, when the summary is not enough.
    pub long_about: Option<&'static str>,
    /// The safety policy both adapters gate and annotate with.
    pub policy: Policy,
    /// Which adapters expose the operation, and as what.
    pub adapters: Adapters,
    /// How a table or CSV shows the operation's redacted output.
    pub view: View,
}

/// An operation's safety policy: the only source of the MCP tool hints and
/// of the CLI's destructive gate.
///
/// Only the presets below exist. Every preset states `destructive` explicitly,
/// including `Some(false)` for reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// The operation changes no state anywhere.
    pub read_only: bool,
    /// The operation removes or overwrites something that already exists.
    /// `Some(true)` is what both adapters confirm before running.
    pub destructive: Option<bool>,
    /// Repeating the operation with the same input has no further effect.
    pub idempotent: bool,
    /// The operation reaches a service outside Profilarr, such as a remote
    /// Git repository.
    pub open_world: bool,
}

impl Policy {
    /// Reads Profilarr's own state.
    pub const READ: Self = Self {
        read_only: true,
        destructive: Some(false),
        idempotent: true,
        open_world: false,
    };
    /// Creates something in Profilarr without reaching an outside service.
    pub const CLOSED_CREATE: Self = Self {
        read_only: false,
        destructive: Some(false),
        idempotent: false,
        open_world: false,
    };
    /// Changes Profilarr's own state; repeating it changes nothing more.
    pub const CLOSED_UPDATE: Self = Self {
        idempotent: true,
        ..Self::CLOSED_CREATE
    };
    /// Creates something by reaching an outside service, such as cloning a
    /// remote Git repository.
    pub const EXTERNAL_CREATE: Self = Self {
        open_world: true,
        ..Self::CLOSED_CREATE
    };
    /// Makes Profilarr act against an outside service, such as pulling from
    /// a remote Git repository.
    pub const EXTERNAL_ACTION: Self = Self::EXTERNAL_CREATE;
    /// A [`Policy::CLOSED_UPDATE`] that can lose data, such as lowering
    /// backup retention.
    pub const DESTRUCTIVE_UPDATE: Self = Self {
        destructive: Some(true),
        ..Self::CLOSED_UPDATE
    };
    /// Permanently removes something.
    pub const DELETE: Self = Self {
        read_only: false,
        destructive: Some(true),
        idempotent: true,
        open_world: false,
    };
}

/// Which adapters expose an operation.
///
/// Every operation is a CLI command. It is also an MCP tool unless it is
/// marked CLI-only, with the reason.
#[derive(Debug, Clone, Copy)]
pub enum Adapters {
    /// Exposed as a CLI command and an MCP tool.
    Both {
        /// The CLI command.
        #[cfg(feature = "cli")]
        cli: CliFace,
        /// The MCP tool.
        #[cfg(feature = "mcp")]
        mcp: McpFace,
    },
    /// Exposed only as a CLI command.
    CliOnly {
        /// The CLI command.
        #[cfg(feature = "cli")]
        cli: CliFace,
        /// Why the MCP server does not expose it.
        reason: &'static str,
    },
}

impl Adapters {
    /// The CLI command that runs the operation.
    #[cfg(feature = "cli")]
    pub const fn cli(&self) -> &CliFace {
        match self {
            Self::Both { cli, .. } | Self::CliOnly { cli, .. } => cli,
        }
    }

    /// The MCP tool that runs the operation, if the server exposes it.
    #[cfg(feature = "mcp")]
    pub const fn mcp(&self) -> Option<&McpFace> {
        match self {
            Self::Both { mcp, .. } => Some(mcp),
            Self::CliOnly { .. } => None,
        }
    }
}

/// Where an operation appears in the CLI's command tree.
#[cfg(feature = "cli")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliFace {
    /// The top-level command group, such as `databases`.
    pub group: &'static str,
    /// The leaf command within the group, such as `delete`.
    pub name: &'static str,
    /// A top-level command that runs the operation outside its group.
    pub shortcut: Option<Shortcut>,
    /// An explicit position among the group's commands; otherwise the
    /// catalogue order decides.
    pub display_order: Option<usize>,
}

/// A top-level command that runs an operation outside its group.
#[cfg(feature = "cli")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// The command name.
    pub name: &'static str,
    /// The command's one-line help.
    pub about: &'static str,
}

/// How an operation appears as an MCP tool.
#[cfg(feature = "mcp")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpFace {
    /// The tool name, `profilarr_<verb>_<noun>`.
    pub name: &'static str,
    /// The sentence-case tool title.
    pub title: &'static str,
    /// The tool description the model reads.
    pub description: &'static str,
}
