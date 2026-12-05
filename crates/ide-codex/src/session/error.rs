//! Why a session cannot do what was asked.

use std::path::PathBuf;

use crate::version::Version;
use crate::wire::RpcError;

/// Why a session cannot do what was asked.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionError {
    /// The program is not there.
    NotFound(PathBuf),
    /// The process did not start.
    Start(String),
    /// The installed Codex is older than this build was tested against, or its version could not be read; the
    /// UI falls back to `codex-acp`.
    Unsupported {
        /// What `codex --version` named.
        found: Option<Version>,
        /// The oldest release tested.
        tested: Version,
    },
    /// Codex needs an OpenAI sign-in before a turn can run; `Session::login` starts one.
    SignIn,
    /// The server answered a request with an error.
    Server(RpcError),
    /// The server's answer has another shape than the protocol describes.
    Malformed(String),
    /// No request with this id waits for this kind of answer.
    UnknownRequest(String),
    /// The session has no setting or mode with this id.
    UnknownOption(String),
    /// A turn is being started; a message can follow once it runs.
    Busy,
    /// Too many requests or writes are waiting for the server.
    Congested,
    /// No answer came in time.
    Timeout,
    /// The session has ended or has not opened its thread yet.
    Closed,
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::NotFound(path) => write!(f, "{} is not there", path.display()),
            SessionError::Start(why) => write!(f, "codex did not start: {why}"),
            SessionError::Unsupported {
                found: Some(found),
                tested,
            } => {
                write!(f, "codex {found} is older than {tested}")
            }
            SessionError::Unsupported { found: None, .. } => f.write_str("the version of codex is unknown"),
            SessionError::SignIn => f.write_str("codex asks for a sign-in"),
            SessionError::Server(error) => write!(f, "{error}"),
            SessionError::Malformed(why) => write!(f, "codex answered unexpectedly: {why}"),
            SessionError::UnknownRequest(id) => write!(f, "no request {id} waits for this answer"),
            SessionError::UnknownOption(id) => write!(f, "codex has no setting {id}"),
            SessionError::Busy => f.write_str("a turn is starting"),
            SessionError::Congested => f.write_str("the Codex request queue is full"),
            SessionError::Timeout => f.write_str("codex did not answer in time"),
            SessionError::Closed => f.write_str("the session has ended"),
        }
    }
}

impl std::error::Error for SessionError {}

impl ide_core::explain::Explain for SessionError {
    fn explain(&self) -> String {
        use splat_i18n::{t, tf};
        match self {
            SessionError::SignIn => {
                t("Codex braucht eine Anmeldung. Melde dich im Terminal mit „codex login“ an.").to_string()
            }
            SessionError::Unsupported { tested, .. } => {
                tf("Diese Version von Codex ist älter als {}.", &[&tested.to_string()])
            }
            other => tf("Codex: {}", &[&other.to_string()]),
        }
    }
}

impl ide_agent_core::Failure for SessionError {
    fn kind(&self) -> ide_agent_core::FailureKind {
        use ide_agent_core::FailureKind;
        match self {
            SessionError::NotFound(_) => FailureKind::NotFound,
            SessionError::Start(why) => FailureKind::Start(why.clone()),
            SessionError::Unsupported { .. } => FailureKind::Unsupported,
            SessionError::SignIn => FailureKind::SignIn(None),
            _ => FailureKind::Other,
        }
    }

    fn error_kind(&self) -> ide_agent_core::ErrorKind {
        use ide_agent_core::ErrorKind;
        match self {
            SessionError::Busy => ErrorKind::Busy,
            SessionError::Closed => ErrorKind::Closed,
            SessionError::Timeout => ErrorKind::Timeout,
            SessionError::Server(_) => ErrorKind::Refused,
            _ => ErrorKind::Failed,
        }
    }
}

impl From<ide_agent_core::StartError> for SessionError {
    fn from(error: ide_agent_core::StartError) -> SessionError {
        match error {
            ide_agent_core::StartError::NotFound(path) => SessionError::NotFound(path),
            ide_agent_core::StartError::Start(why) => SessionError::Start(why),
        }
    }
}

impl SessionError {
    /// Whether the server does not know the method or a field of it: an older Codex, or an experimental method the
    /// connection did not ask for. The UI greys out what needs it instead of reporting an error.
    pub fn is_unsupported(&self) -> bool {
        match self {
            SessionError::Server(error) => {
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
    use super::*;

    #[test]
    fn unknown_methods_and_experimental_ones_count_as_unsupported() {
        let server = |code, message: &str| SessionError::Server(RpcError::new(code, message));
        assert!(server(-32601, "method not found").is_unsupported());
        assert!(server(-32600, "Invalid request: unknown variant `memory/status`").is_unsupported());
        assert!(server(-32600, "memory/status requires experimentalApi capability").is_unsupported());
        assert!(!server(-32600, "no rollout found for thread id").is_unsupported());
        assert!(!SessionError::Timeout.is_unsupported());
    }
}
