//! Injectable standard streams and whether each one is a terminal.

use std::io::{self, IsTerminal, Read, Write};

/// An output stream that reports whether it is a terminal.
///
/// Tables fit the width of a terminal, and output is coloured on one unless the
/// environment says otherwise, so a test can fake a terminal by overriding
/// [`Output::is_terminal`] and [`Output::terminal_width`].
pub trait Output: Write {
    /// Whether the stream is an interactive terminal. Defaults to `false`.
    fn is_terminal(&self) -> bool {
        false
    }

    /// The terminal's width in columns. Defaults to `None`: a table on a
    /// terminal then fits the terminal behind the process's stdout.
    fn terminal_width(&self) -> Option<u16> {
        None
    }
}

/// An input stream that reports whether it is a terminal.
pub trait Input: Read {
    /// Whether the stream is an interactive terminal. Defaults to `false`.
    fn is_terminal(&self) -> bool {
        false
    }
}

impl Output for Vec<u8> {}

impl Input for &[u8] {}

impl Output for io::StdoutLock<'_> {
    fn is_terminal(&self) -> bool {
        IsTerminal::is_terminal(self)
    }
}

impl Output for io::StderrLock<'_> {
    fn is_terminal(&self) -> bool {
        IsTerminal::is_terminal(self)
    }
}

impl Input for io::StdinLock<'_> {
    fn is_terminal(&self) -> bool {
        IsTerminal::is_terminal(self)
    }
}
