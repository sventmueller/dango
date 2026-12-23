//! What kinds of failure a call of a session has.

use ide_core::unknown::reads_unknown_as;
use serde::{Deserialize, Serialize};

/// What kind of failure an [`AgentError`](crate::AgentError) is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ErrorKind {
    /// The session still starts the turn before; the same call goes through a moment later.
    Busy,
    /// The session or its process has ended.
    Closed,
    /// The agent did not answer in time.
    Timeout,
    Refused,
    /// The path does not offer the call.
    Unsupported,
    Failed,
}

reads_unknown_as!(ErrorKind, |_| ErrorKind::Failed);
