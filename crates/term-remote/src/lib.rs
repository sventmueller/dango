//! Workspaces on another machine (E25): the target a workspace connects to, one master connection per workspace over
//! the system's OpenSSH that every terminal and agent of the workspace shares, the commands that run there whatever
//! the user's shell is, and the helper that answers ssh's questions about passwords and host keys through the app.

pub mod askpass;
mod connection;
pub mod registry;
mod script;
mod session;
pub mod stand_in;
mod target;
mod transcript;

pub use connection::{Connection, Probe, State, control_path, end_stale};
pub use script::{agent_script, through_any_shell};
pub use stand_in::Forward;
pub use target::Target;
pub use transcript::{claude_transcript, claude_transcript_through};

/// The OpenSSH client of macOS, which reads the user's `~/.ssh/config`, keys and agent (A6).
pub const SSH: &str = "/usr/bin/ssh";

/// Makes a workspace's folder on this Mac; blocks on the disk.
pub fn make_folder(base: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(base)
}

/// Removes the folder `dir` of a workspace on this Mac and all in it; blocks on the disk.
pub fn remove_folder(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(dir)
}
