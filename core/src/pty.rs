//! Local shells running in a pseudo-terminal.

use std::io::{self, Read, Write};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};

use crate::output::Output;
use crate::shell::Shell;

/// How much is read from the pty at a time.
const READ: usize = 16 * 1024;

/// A terminal's size, in cells and in the pixels of one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub cols: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

impl From<Size> for PtySize {
    fn from(size: Size) -> Self {
        PtySize {
            rows: size.rows,
            cols: size.cols,
            pixel_width: size.cell_width,
            pixel_height: size.cell_height,
        }
    }
}

/// Called whenever a shell has new output. Shared with the reader thread.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// How a process ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExitStatus {
    Code(u32),
    Signal(String),
    /// The connection ended before the shell said how it ended.
    Closed,
}

impl std::fmt::Display for ExitStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(code) => write!(f, "with code {code}"),
            Self::Signal(signal) => write!(f, "with signal {signal}"),
            Self::Closed => write!(f, "because the connection closed"),
        }
    }
}

/// A shell running behind a pseudo-terminal.
///
/// The handle is cheap to clone, and every clone writes to the same process.
/// The process is terminated when the last clone is dropped.
#[derive(Clone)]
pub struct LocalShell(Arc<Inner>);

struct Inner {
    /// The master side is only `Send`, not `Sync`, so it is behind a lock to share the
    /// shell between threads. Every use of it is short.
    master: Mutex<Box<dyn portable_pty::MasterPty + Send>>,
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    input: Sender<Vec<u8>>,
    output: Arc<Output>,
}

impl LocalShell {
    /// Start the user's shell in a new pseudo-terminal of the given `size`.
    pub fn spawn(size: Size, waker: Waker) -> io::Result<Self> {
        let pair = native_pty_system().openpty(size.into()).map_err(to_io)?;

        let mut command = shell_command();
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let child = pair.slave.spawn_command(command).map_err(to_io)?;
        // Our copy of the slave end must go, or the reader would never see the end of the output.
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader().map_err(to_io)?;
        let mut writer = pair.master.take_writer().map_err(to_io)?;

        let (input, pending) = channel::<Vec<u8>>();
        let output = Arc::new(Output::default());

        let arrived = Arc::clone(&output);
        thread::Builder::new().name("shell-output".into()).spawn(move || {
            let mut buf = [0u8; READ];
            loop {
                let read = match reader.read(&mut buf) {
                    // Reading a Linux pty fails once the shell is gone.
                    Ok(read) => read,
                    Err(_) => break,
                };
                if read == 0 {
                    break;
                }
                arrived.push(&buf[..read]);
                waker();
            }
            // The output ended; let the consumer notice.
            waker();
        })?;

        thread::Builder::new().name("shell-input".into()).spawn(move || {
            for bytes in pending {
                if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
        })?;

        Ok(Self(Arc::new(Inner {
            master: Mutex::new(pair.master),
            child: Mutex::new(Some(child)),
            input,
            output,
        })))
    }

    /// Append the output that arrived since the last call to `into`.
    pub fn collect_output(&self, into: &mut Vec<u8>) {
        self.0.output.copy_to(into);
    }

    /// Send bytes to the shell's input.
    pub fn write(&self, bytes: &[u8]) {
        // An error means the shell is gone; there is nothing left to tell it.
        let _ = self.0.input.send(bytes.to_vec());
    }

    pub fn resize(&self, size: Size) -> io::Result<()> {
        self.0.master.lock().unwrap().resize(size.into()).map_err(to_io)
    }

    /// How the shell ended, or `None` while it is running.
    pub fn exit_status(&self) -> io::Result<Option<ExitStatus>> {
        let mut child = self.0.child.lock().unwrap();
        match child.as_mut().map(|child| child.try_wait()).transpose()?.flatten() {
            Some(status) => {
                *child = None;
                Ok(Some(if let Some(signal) = status.signal() {
                    ExitStatus::Signal(signal.to_owned())
                } else {
                    ExitStatus::Code(status.exit_code())
                }))
            },
            None => Ok(None),
        }
    }

    /// Terminate the shell.
    pub fn kill(&self) -> io::Result<()> {
        match self.0.child.lock().unwrap().as_mut() {
            Some(child) => child.kill(),
            None => Ok(()),
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.output.close();
        if let Some(child) = self.child.get_mut().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
}

impl Shell for LocalShell {
    fn collect_output(&self, into: &mut Vec<u8>) {
        self.0.output.copy_to(into);
    }

    fn write(&self, bytes: &[u8]) {
        let _ = self.0.input.send(bytes.to_vec());
    }

    fn resize(&self, size: Size) -> io::Result<()> {
        LocalShell::resize(self, size)
    }

    fn exit_status(&self) -> io::Result<Option<ExitStatus>> {
        LocalShell::exit_status(self)
    }

    fn kill(&self) -> io::Result<()> {
        LocalShell::kill(self)
    }
}

/// The command that starts the user's shell.
fn shell_command() -> CommandBuilder {
    #[cfg(unix)]
    let mut command = {
        // `CRABSHELL_SHELL` replaces the shell named in `$SHELL`.
        let shell = std::env::var_os("CRABSHELL_SHELL")
            .or_else(|| std::env::var_os("SHELL"))
            .filter(|shell| !shell.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        let name = std::path::Path::new(&shell).file_name().and_then(|name| name.to_str());
        let mut command = CommandBuilder::new(&shell);
        // A login shell reads the profile files, so `PATH` matches what the system's terminal gives.
        match name {
            Some("bash") => {
                command.arg("--login");
            },
            Some("zsh" | "fish" | "ksh" | "sh" | "dash") => {
                command.arg("-l");
            },
            _ => (),
        }
        command
    };
    #[cfg(windows)]
    let mut command = match std::env::var_os("CRABSHELL_SHELL").filter(|shell| !shell.is_empty()) {
        Some(shell) => CommandBuilder::new(shell),
        None => {
            let mut command = CommandBuilder::new("powershell.exe");
            command.arg("-NoLogo");
            command
        },
    };

    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        if !home.is_empty() {
            command.cwd(home);
        }
    }
    command
}

fn to_io(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}
