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
    /// The path's log words, where they say more; they stay in this process.
    #[serde(skip)]
    pub detail: Option<String>,
}

impl AgentError {
    /// A failure of kind `kind` that reads `text`.
    pub fn new(kind: ErrorKind, text: impl Into<String>) -> AgentError {
        AgentError {
            kind,
            text: text.into(),
            detail: None,
        }
    }

    /// The failure with `detail` for the log.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> AgentError {
        self.detail = Some(detail.into()).filter(|detail| *detail != self.text);
        self
    }

    /// The path does not offer the call; `what` names it in the log.
    pub fn unsupported(what: &str) -> AgentError {
        AgentError::new(
            ErrorKind::Unsupported,
            splat_i18n::t("Dieser Agent kann das hier nicht."),
        )
        .with_detail(format!("this agent takes no {what}"))
    }

    /// The path's own `error` in the user's words, with its log words beside them.
    pub fn explained<E: Failure + std::fmt::Display + ?Sized>(error: &E) -> AgentError {
        AgentError::new(error.error_kind(), error.explain()).with_detail(error.to_string())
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
        f.write_str(&self.text)?;
        match &self.detail {
            Some(detail) => write!(f, " ({detail})"),
            None => Ok(()),
        }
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
            AgentError::new(ErrorKind::Closed, "Die Sitzung ist beendet.").with_detail("the session has ended")
        );
        assert_eq!(explained.explain(), "Die Sitzung ist beendet.");
        assert_eq!(
            explained.to_string(),
            "Die Sitzung ist beendet. (the session has ended)",
            "the log reads both"
        );
        assert!(!explained.is_busy() && AgentError::new(ErrorKind::Busy, "").is_busy());
        let refused = AgentError::unsupported("modes");
        assert_eq!(
            (refused.kind, refused.text.as_str(), refused.detail.as_deref()),
            (
                ErrorKind::Unsupported,
                "Dieser Agent kann das hier nicht.",
                Some("this agent takes no modes")
            )
        );
    }

    #[test]
    fn the_log_words_never_leave_the_process() {
        let sent = serde_json::to_string(&AgentError::explained(&Gone)).unwrap();
        assert_eq!(sent, r#"{"kind":"closed","text":"Die Sitzung ist beendet."}"#);
        let read: AgentError = serde_json::from_str(&sent).unwrap();
        assert_eq!(read, AgentError::new(ErrorKind::Closed, "Die Sitzung ist beendet."));
    }

    #[derive(Debug)]
    struct Refused;

    impl Explain for Refused {
        fn explain(&self) -> String {
            "Der Agent hat abgelehnt.".into()
        }
    }

    impl std::fmt::Display for Refused {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Der Agent hat abgelehnt.")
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
        let explained = AgentError::explained(&Refused);
        assert_eq!((explained.kind, explained.detail), (ErrorKind::Failed, None));
    }
}
