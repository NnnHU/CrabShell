//! CrabShell core: terminal emulation, processes and remote sessions.
//!
//! This crate never depends on a GUI toolkit; the app crate draws what it
//! produces.

mod output;

pub mod net;
pub mod pty;
pub mod shell;
pub mod ssh;
pub mod terminal;

pub use shell::Shell;
