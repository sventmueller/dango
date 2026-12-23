//! Why a session cannot do what was asked.

use ide_agent_core::session_error::{OwnWords, explain_shared};
use ide_agent_core::{ErrorKind, FailureKind, PathFailure, Version};

use crate::wire::RpcError;

/// Why a session cannot do what was asked. Its sign-in failure means Codex needs an OpenAI sign-in before a turn can
/// run, which `Session::login` starts.
pub type SessionError = ide_agent_core::SessionError<CodexError>;

/// What only a Codex session fails with.
#[derive(Debug, Clone, PartialEq)]
pub enum CodexError {
    /// The installed Codex is older than this build was tested against, or its version could not be read; the
    /// UI falls back to `codex-acp`.
    Unsupported {
        /// What `codex --version` named.
        found: Option<Version>,
        /// The oldest release tested.
        tested: Version,
    },
    Server(RpcError),
    /// The server's answer has another shape than the protocol describes.
    Malformed(String),
    /// The session has no setting or mode with this id.
    UnknownOption(String),
    /// The answer to the form field with this key does not fit its type, or the required field has none.
    InvalidAnswer(String),
    /// Too many requests or writes are waiting for the server.
    Congested,
}

impl From<RpcError> for CodexError {
    fn from(error: RpcError) -> CodexError {
        CodexError::Server(error)
    }
}

impl PathFailure for CodexError {
    fn describe(error: &SessionError, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match error {
            SessionError::NotFound(path) => write!(f, "{} is not there", path.display()),
            SessionError::NotStarted(why) => write!(f, "codex did not start: {why}"),
            SessionError::SignIn(_) => f.write_str("codex asks for a sign-in"),
            SessionError::UnknownRequest(id) => write!(f, "no request {id} waits for this answer"),
            SessionError::Busy => f.write_str("a turn is starting"),
            SessionError::Timeout => f.write_str("codex did not answer in time"),
            SessionError::Closed => f.write_str("the session has ended"),
            SessionError::Own(CodexError::Unsupported {
                found: Some(found),
                tested,
            }) => {
                write!(f, "codex {found} is older than {tested}")
            }
            SessionError::Own(CodexError::Unsupported { found: None, .. }) => {
                f.write_str("the version of codex is unknown")
            }
            SessionError::Own(CodexError::Server(error)) => write!(f, "{error}"),
            SessionError::Own(CodexError::Malformed(why)) => write!(f, "codex answered unexpectedly: {why}"),
            SessionError::Own(CodexError::UnknownOption(id)) => write!(f, "codex has no setting {id}"),
            SessionError::Own(CodexError::InvalidAnswer(field)) => {
                write!(f, "the answer for {field} does not fit the form")
            }
            SessionError::Own(CodexError::Congested) => f.write_str("the Codex request queue is full"),
        }
    }

    fn explain(error: &SessionError) -> String {
        use splat_i18n::{t, tf};
        explain_shared(error, |own| match own {
            OwnWords::SignIn(_) => {
                t("Codex braucht eine Anmeldung. Melde dich im Terminal mit „codex login“ an.").to_string()
            }
            OwnWords::Own(CodexError::Unsupported { tested, .. }) => {
                tf("Diese Version von Codex ist älter als {}.", &[&tested.to_string()])
            }
            OwnWords::Own(CodexError::Server(error)) => tf("Codex: {}", &[&error.to_string()]),
            OwnWords::Own(CodexError::Malformed(why)) => tf("Unerwartete Antwort: {}", &[why]),
            OwnWords::Own(CodexError::UnknownOption(id)) => tf("Der Agent kennt die Einstellung {} nicht.", &[id]),
            OwnWords::Own(CodexError::InvalidAnswer(field)) => {
                tf("Die Antwort auf {} passt nicht zum Formular.", &[field])
            }
            OwnWords::Own(CodexError::Congested) => t("Der Agent nimmt gerade keine weiteren Anfragen an.").to_string(),
        })
    }

    fn kind(&self) -> FailureKind {
        match self {
            CodexError::Unsupported { .. } => FailureKind::Unsupported,
            _ => FailureKind::Other,
        }
    }

    fn error_kind(&self) -> ErrorKind {
        match self {
            CodexError::Server(_) => ErrorKind::Refused,
            _ => ErrorKind::Failed,
        }
    }

    /// Whether the server does not know the method or a field of it: an older Codex, or an experimental method the
    /// connection did not ask for.
    fn is_unsupported(&self) -> bool {
        match self {
            CodexError::Server(error) => {
                error.code == RpcError::METHOD_NOT_FOUND
                    || (error.code == RpcError::INVALID_REQUEST
                        && (error.message.contains("unknown variant") || error.message.contains("experimentalApi")))
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_core::explain::Explain;

    use super::*;

    #[test]
    fn a_failure_reads_in_the_users_words_and_the_servers_own_stay() {
        let missing = SessionError::NotFound("/opt/codex".into());
        assert_eq!(missing.explain(), "/opt/codex wurde nicht gefunden.");
        assert_eq!(SessionError::Closed.explain(), "Die Sitzung ist beendet.");
        assert_eq!(
            SessionError::Own(CodexError::UnknownOption("speed".into())).explain(),
            "Der Agent kennt die Einstellung speed nicht."
        );
        let refused = RpcError::new(-32600, "no rollout found");
        assert_eq!(
            SessionError::Own(CodexError::Server(refused.clone())).explain(),
            format!("Codex: {refused}")
        );
    }

    #[test]
    fn unknown_methods_and_experimental_ones_count_as_unsupported() {
        let server = |code, message: &str| SessionError::Own(CodexError::Server(RpcError::new(code, message)));
        assert!(server(-32601, "method not found").is_unsupported());
        assert!(server(-32600, "Invalid request: unknown variant `memory/status`").is_unsupported());
        assert!(server(-32600, "memory/status requires experimentalApi capability").is_unsupported());
        assert!(!server(-32600, "no rollout found for thread id").is_unsupported());
        assert!(!SessionError::Timeout.is_unsupported());
    }
}
