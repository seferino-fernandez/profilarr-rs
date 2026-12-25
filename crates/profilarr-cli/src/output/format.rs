//! The output format a run asked for and how its terminal looks.

use profilarr_core::env::{Env, env_non_empty};

/// Output format for CLI commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum OutputFormat {
    /// Human-readable table (default).
    Table,
    /// JSON (pretty-printed).
    Json,
    /// CSV with a header row.
    Csv,
}

/// How wide a table may grow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableWidth {
    /// Every cell up to its first line break, as when stdout is a pipe or a
    /// file.
    Unbounded,
    /// At most this many columns, as on a terminal of that width.
    Columns(u16),
    /// The width of the terminal behind the process's stdout.
    Terminal,
}

impl TableWidth {
    /// The width left for a table that starts `columns` in from the edge. The
    /// width of the terminal behind stdout is not known here and stays.
    pub(crate) fn minus(self, columns: usize) -> Self {
        match self {
            Self::Columns(width) => {
                Self::Columns(width.saturating_sub(u16::try_from(columns).unwrap_or(u16::MAX)))
            }
            Self::Unbounded | Self::Terminal => self,
        }
    }
}

/// What the stream a table goes to can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    /// How wide tables may grow.
    pub(crate) width: TableWidth,
    /// Whether ANSI styling reaches the stream.
    pub(crate) colour: bool,
}

impl Look {
    /// The look of a stream that is a terminal of `terminal_width` columns
    /// or not a terminal at all, with colour settings read from `env`.
    pub(crate) fn resolve(is_terminal: bool, terminal_width: Option<u16>, env: &impl Env) -> Self {
        let width = match (is_terminal, terminal_width) {
            (true, Some(columns)) => TableWidth::Columns(columns),
            (true, None) => TableWidth::Terminal,
            (false, _) => TableWidth::Unbounded,
        };
        Self {
            width,
            colour: colour(is_terminal, env),
        }
    }
}

/// Decides colour for help, errors, logs and tables alike, from `env` instead
/// of the process: `NO_COLOR` wins, then `CLICOLOR_FORCE`, then `CLICOLOR=0`,
/// then whether the stream is a terminal whose `TERM` is not `dumb`.
pub(crate) fn colour(is_terminal: bool, env: &impl Env) -> bool {
    if env_non_empty(env, "NO_COLOR").is_some() {
        false
    } else if env_non_empty(env, "CLICOLOR_FORCE").is_some_and(|value| value != "0") {
        true
    } else if env.get("CLICOLOR").as_deref() == Some("0") {
        false
    } else {
        is_terminal && env.get("TERM").as_deref() != Some("dumb")
    }
}

#[cfg(test)]
mod tests {
    use profilarr_core::env::MapEnv;

    use super::{Look, TableWidth};

    fn colour(is_terminal: bool, env: &MapEnv) -> bool {
        Look::resolve(is_terminal, None, env).colour
    }

    #[test]
    fn no_color_beats_clicolor_force_which_beats_the_terminal() {
        let empty = MapEnv::new();
        assert!(colour(true, &empty));
        assert!(!colour(false, &empty));
        let force = MapEnv::new().with("CLICOLOR_FORCE", "1");
        assert!(colour(false, &force));
        assert!(!colour(false, &MapEnv::new().with("CLICOLOR_FORCE", "0")));
        assert!(!colour(true, &force.with("NO_COLOR", "1")));
        assert!(!colour(true, &MapEnv::new().with("CLICOLOR", "0")));
        let dumb = MapEnv::new().with("TERM", "dumb");
        assert!(!colour(true, &dumb));
        assert!(colour(true, &dumb.with("CLICOLOR_FORCE", "1")));
        assert!(colour(true, &MapEnv::new().with("NO_COLOR", "")));
    }

    #[test]
    fn only_a_terminal_bounds_the_width() {
        let env = MapEnv::new();
        assert_eq!(
            Look::resolve(true, Some(80), &env).width,
            TableWidth::Columns(80)
        );
        assert_eq!(
            Look::resolve(false, Some(80), &env).width,
            TableWidth::Unbounded
        );
        assert_eq!(Look::resolve(true, None, &env).width, TableWidth::Terminal);
    }
}
