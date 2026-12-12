//! What a session tells the one who started it, on the session's own threads, and what a failure it reports means.

use ide_core::explain::Explain;
use ide_thread::Change;
use serde::{Deserialize, Serialize};

/// What a session tells the one who started it, on one of the session's threads. `E` is the path's error.
#[derive(Debug, Clone, PartialEq)]
pub enum Event<E> {
    /// The thread changed.
    Changed(Vec<Change>),
    /// What the agent, its account or the session offers changed.
    Capabilities,
    /// Something keeps the session from working, such as a missing sign-in or a release too old.
    Failed(E),
    /// The process ended; its last error output is attached.
    Ended {
        /// The end of what the agent wrote to stderr.
        stderr: String,
    },
    /// The Remote Control connection changed (Claude, Codex's shared server).
    RemoteControl,
    /// The event stream broke off while the agent runs; what happens until it is open again is lost, so the thread
    /// may lag behind the agent until it is read again (OpenCode).
    StreamGap,
    /// The event stream is open again after a gap; the events in between stay lost (OpenCode).
    StreamResumed,
    /// The MCP server of this name changed its state (OpenCode).
    McpChanged(String),
    /// A sign-in to the agent's account that the app started has ended (Codex).
    Login {
        /// The agent's id of the sign-in.
        login_id: Option<String>,
        /// Whether it succeeded.
        success: bool,
        /// Why not.
        error: Option<String>,
    },
    /// The thread's goal was set, changed or cleared (Codex).
    Goal,
    /// The OAuth sign-in to an MCP server has ended (Codex).
    McpLogin {
        /// The server.
        server: String,
        /// Whether it succeeded.
        success: bool,
        /// Why not.
        error: Option<String>,
    },
}

/// What a failure a session reports means for the one who started it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// The agent's program is not there.
    NotFound,
    /// The process or its session did not start, in the path's words.
    Start(String),
    /// The agent wants a sign-in before a turn can run; its own words, where it gave any.
    SignIn(Option<String>),
    /// The installed release is older than this build was tested against.
    Unsupported,
    /// The agent speaks another version of the protocol.
    Version(u16),
    /// The agent refused to rewind the conversation and ended; its reason.
    RewindRejected(String),
    /// Anything else, such as a request of a running session the agent refused.
    Other,
}

/// A path's error as a session reports it.
pub trait Failure: Explain {
    /// What it means for the one who started the session.
    fn kind(&self) -> FailureKind;

    /// What kind of failure it is when a call of the session returns it.
    fn error_kind(&self) -> crate::ErrorKind {
        crate::ErrorKind::Failed
    }
}
