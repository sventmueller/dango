//! Why a session did not take a message, and how a failure of its agent goes to the user and to the log.

use ide_agent_core::AgentError;
use ide_core::explain::Explain;
use ide_core::unknown::reads_unknown_as;
use serde::{Deserialize, Serialize};

use crate::path::PathKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum SendError {
    /// The session has ended or is being stopped.
    Ended,
    /// The path takes no schema for an answer.
    NoSchema(PathKind),
    /// The path refused the message, in its own words.
    Refused(String),
    /// Too many prompts wait already (E435).
    Full,
}

reads_unknown_as!(SendError, |unknown| SendError::Refused(unknown.kind().to_owned()));

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::Ended => f.write_str("the session has ended"),
            SendError::NoSchema(path) => write!(f, "{path:?} takes no schema for its answer"),
            SendError::Refused(why) => f.write_str(why),
            SendError::Full => f.write_str("too many prompts wait for the session"),
        }
    }
}

impl std::error::Error for SendError {}

impl Explain for SendError {
    fn explain(&self) -> String {
        match self {
            SendError::Ended => crate::words::gone().0,
            SendError::NoSchema(_) => AgentError::unsupported("schema for its answer").text,
            SendError::Refused(why) => why.clone(),
            SendError::Full => splat_i18n::t("Der Agent nimmt gerade keine weiteren Anfragen an.").to_owned(),
        }
    }
}

/// What a call says whose session ended.
pub(super) fn ended() -> AgentError {
    AgentError::explained(&ide_acp::SessionError::Closed)
}

/// The user's words of `error`, whose log words go to the log with `what` failed.
pub(super) fn told(what: &str, error: AgentError) -> String {
    if error.detail.is_some() {
        ide_core::diag::report(what, &error);
    }
    error.text
}
