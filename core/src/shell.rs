//! What the application needs from a shell, local or remote.

use std::io;

use crate::pty::{ExitStatus, Size};

/// A shell behind a terminal.
///
/// Implementations are shared, so that the terminal can write to them while the
/// application reads their output and watches for their end.
pub trait Shell: Send + Sync {
    /// Append the output that arrived since the last call to `into`.
    fn collect_output(&self, into: &mut Vec<u8>);

    /// Send bytes to the shell's input.
    fn write(&self, bytes: &[u8]);

    fn resize(&self, size: Size) -> io::Result<()>;

    /// How the shell ended, or `None` while it is running.
    fn exit_status(&self) -> io::Result<Option<ExitStatus>>;

    /// Terminate the shell.
    fn kill(&self) -> io::Result<()>;
}
