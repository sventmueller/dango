//! Workspaces on another machine (E25): the target a workspace connects to, one master connection per workspace over
//! the system's OpenSSH that every terminal and agent of the workspace shares, the commands that run there whatever
//! the user's shell is, which folder there a folder here stands for ([`path_map`]), and the helper that answers the
//! questions of ssh and git about passwords and host keys through the app.

pub mod askpass;
mod connection;
#[doc(hidden)]
#[cfg(feature = "fuzzing")]
pub mod fuzzing;
pub mod packed;
pub mod path_map;
pub mod registry;
mod script;
pub mod server;
mod session;
pub mod stand_in;
mod target;
mod timed_scripts;
mod transcript;

pub use connection::{Connection, Probe, State, control_path, end_stale};
pub use script::{FIND_SERVER, agent_script, through_any_shell, through_server, with_server};
pub use stand_in::Forward;
pub use target::Target;
pub use transcript::{claude_transcript, claude_transcript_through};

/// The OpenSSH client of macOS, which reads the user's `~/.ssh/config`, keys and agent (A6).
pub const SSH: &str = "/usr/bin/ssh";
