//! Why a call of an [`AgentSession`](crate::AgentSession) did not go through: what kind of failure it was, for the
//! driver, and the words the user reads.

use ide_core::explain::Explain;
use ide_core::unknown::reads_unknown_as;
use serde::{Deserialize, Serialize};

use crate::event::Failure;

/// What kind of failure an [`AgentError`] is.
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

/// Why a call of a session did not go through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentError {
    pub kind: ErrorKind,
    /// What went wrong, as the user reads it.
    pub text: String,
}

impl AgentError {
    /// A failure of kind `kind` that reads `text`.
    pub fn new(kind: ErrorKind, text: impl Into<String>) -> AgentError {
        AgentError {
            kind,
            text: text.into(),
        }
    }

    /// What a path says it cannot do.
    pub fn unsupported(what: &str) -> AgentError {
        AgentError::new(ErrorKind::Unsupported, format!("this agent takes no {what}"))
    }

    /// The path's own `error` in the user's words.
    pub fn explained<E: Failure + ?Sized>(error: &E) -> AgentError {
        AgentError::new(error.error_kind(), error.explain())
    }

    /// The path's own `error` in its log words, as the Codex and OpenCode paths have always shown their refusals.
    pub fn said<E: Failure + std::fmt::Display + ?Sized>(error: &E) -> AgentError {
        AgentError::new(error.error_kind(), error.to_string())
    }

    /// Whether the call goes through when it is made again a moment later.
    pub fn is_busy(&self) -> bool {
        self.kind == ErrorKind::Busy
    }
}

impl Explain for AgentError {
    fn explain(&self) -> String {
        self.text.clone()
    }
}

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for AgentError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::FailureKind;

    #[derive(Debug)]
    struct Gone;

    impl Explain for Gone {
        fn explain(&self) -> String {
            "Die Sitzung ist beendet.".into()
        }
    }

    impl std::fmt::Display for Gone {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("the session has ended")
        }
    }

    impl Failure for Gone {
        fn kind(&self) -> FailureKind {
            FailureKind::Other
        }
        fn error_kind(&self) -> ErrorKind {
            ErrorKind::Closed
        }
    }

    #[test]
    fn a_path_error_keeps_its_kind_and_the_words_it_was_given() {
        let explained = AgentError::explained(&Gone);
        assert_eq!(
            explained,
            AgentError::new(ErrorKind::Closed, "Die Sitzung ist beendet.")
        );
        assert_eq!(explained.explain(), "Die Sitzung ist beendet.");
        assert_eq!(explained.to_string(), "Die Sitzung ist beendet.");
        assert_eq!(AgentError::said(&Gone).text, "the session has ended");
        assert!(!explained.is_busy() && AgentError::new(ErrorKind::Busy, "").is_busy());
        let refused = AgentError::unsupported("modes");
        assert_eq!(
            (refused.kind, refused.text.as_str()),
            (ErrorKind::Unsupported, "this agent takes no modes")
        );
    }

    #[derive(Debug)]
    struct Refused;

    impl Explain for Refused {
        fn explain(&self) -> String {
            "Der Agent hat abgelehnt.".into()
        }
    }

    impl Failure for Refused {
        fn kind(&self) -> FailureKind {
            FailureKind::Other
        }
    }

    #[test]
    fn a_path_error_without_a_kind_of_its_own_fails_the_call() {
        assert_eq!(Refused.error_kind(), ErrorKind::Failed);
        assert_eq!(AgentError::explained(&Refused).kind, ErrorKind::Failed);
    }
}
