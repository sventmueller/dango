//! Why a session cannot do what was asked.

use ide_agent_core::{ErrorKind, FailureKind, PathFailure};

use super::ServerError;
use crate::http::HttpError;
use crate::version::Version;

/// Why a session cannot do what was asked. Its sign-in failure means no provider offers a model, so no turn can run
/// before one is connected; a busy session starts a turn, and a message can follow once it runs, or runs one, which
/// a command waits for.
pub type SessionError = ide_agent_core::SessionError<OpenCodeError>;

/// What only an OpenCode session fails with.
#[derive(Debug, Clone, PartialEq)]
pub enum OpenCodeError {
    /// The installed OpenCode is older than this build was tested against, or its version could not be read; the
    /// UI falls back to `opencode acp`.
    Unsupported {
        /// What `opencode --version` named.
        found: Option<Version>,
        /// The oldest release tested.
        tested: Version,
    },
    /// The request did not reach the server or its answer was not HTTP.
    Http(HttpError),
    Server(ServerError),
    /// The server's answer has another shape than the schema describes.
    Malformed(String),
    /// The session has no setting, agent or option with this id.
    UnknownOption(String),
}

impl From<ServerError> for OpenCodeError {
    fn from(error: ServerError) -> OpenCodeError {
        OpenCodeError::Server(error)
    }
}

impl PathFailure for OpenCodeError {
    fn describe(error: &SessionError, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match error {
            SessionError::NotFound(path) => write!(f, "{} is not there", path.display()),
            SessionError::NotStarted(why) => write!(f, "opencode did not start: {why}"),
            SessionError::SignIn(_) => f.write_str("opencode has no provider with a model"),
            SessionError::UnknownRequest(id) => write!(f, "no request {id} waits for this answer"),
            SessionError::Busy => f.write_str("a turn is starting"),
            SessionError::Timeout => f.write_str("opencode did not answer in time"),
            SessionError::Closed => f.write_str("the session has ended"),
            SessionError::Own(OpenCodeError::Unsupported {
                found: Some(found),
                tested,
            }) => write!(f, "opencode {found} is older than {tested}"),
            SessionError::Own(OpenCodeError::Unsupported { found: None, .. }) => {
                f.write_str("the version of opencode is unknown")
            }
            SessionError::Own(OpenCodeError::Http(error)) => write!(f, "{error}"),
            SessionError::Own(OpenCodeError::Server(error)) => write!(f, "{error}"),
            SessionError::Own(OpenCodeError::Malformed(why)) => write!(f, "opencode answered unexpectedly: {why}"),
            SessionError::Own(OpenCodeError::UnknownOption(id)) => write!(f, "opencode has no setting {id}"),
        }
    }

    fn explain(error: &SessionError) -> String {
        use splat_i18n::{t, tf};
        match error {
            SessionError::SignIn(_) => {
                t("OpenCode hat noch kein Modell. Verbinde einen Anbieter mit „opencode auth login“ im Terminal.")
                    .to_string()
            }
            SessionError::Own(OpenCodeError::Unsupported { tested, .. }) => {
                tf("Diese Version von OpenCode ist älter als {}.", &[&tested.to_string()])
            }
            other => tf("OpenCode: {}", &[&other.to_string()]),
        }
    }

    fn kind(&self) -> FailureKind {
        match self {
            OpenCodeError::Unsupported { .. } => FailureKind::Unsupported,
            _ => FailureKind::Other,
        }
    }

    fn error_kind(&self) -> ErrorKind {
        match self {
            OpenCodeError::Server(_) => ErrorKind::Refused,
            _ => ErrorKind::Failed,
        }
    }

    /// Whether the installed OpenCode lacks what was asked: a release older than the tested one, or a route the
    /// server does not have, which it answers with 404 or 405 and no error of its own (Effect's `RouteNotFound`).
    fn is_unsupported(&self) -> bool {
        match self {
            OpenCodeError::Unsupported { .. } => true,
            OpenCodeError::Server(error) => {
                error.status == 405
                    || (error.status == 404 && error.tag.as_deref().is_none_or(|tag| tag == "RouteNotFound"))
            }
            _ => false,
        }
    }

    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            OpenCodeError::Http(error) => Some(error),
            _ => None,
        }
    }
}
