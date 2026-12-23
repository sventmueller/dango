//! Why a session cannot do what was asked.

use ide_agent_core::session_error::{OwnWords, explain_shared};
use ide_agent_core::{ErrorKind, FailureKind, PathFailure, Version};
use serde_json::Value;

use crate::http::{HttpError, Response};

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

/// An answer of the server with an error status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerError {
    pub status: u16,
    /// The error's `_tag`, such as `SessionNotFoundError`.
    pub tag: Option<String>,
    pub message: String,
}

impl ServerError {
    pub(crate) fn from_response(response: &Response) -> ServerError {
        let body = response.json().unwrap_or(Value::Null);
        let text = |name: &str| body.get(name).and_then(Value::as_str).map(str::to_string);
        ServerError {
            status: response.status,
            tag: text("_tag"),
            message: text("message").unwrap_or_else(|| String::from_utf8_lossy(&response.body).trim().to_string()),
        }
    }
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.tag, self.message.is_empty()) {
            (_, false) => write!(f, "{} ({})", self.message, self.status),
            (Some(tag), true) => write!(f, "{tag} ({})", self.status),
            (None, true) => write!(f, "HTTP {}", self.status),
        }
    }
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
        explain_shared(error, |own| match own {
            OwnWords::SignIn(_) => {
                t("OpenCode hat noch kein Modell. Verbinde einen Anbieter mit „opencode auth login“ im Terminal.")
                    .to_string()
            }
            OwnWords::Own(OpenCodeError::Unsupported { tested, .. }) => {
                tf("Diese Version von OpenCode ist älter als {}.", &[&tested.to_string()])
            }
            OwnWords::Own(OpenCodeError::Server(error)) => tf("OpenCode: {}", &[&error.to_string()]),
            OwnWords::Own(OpenCodeError::Malformed(why)) => tf("Unerwartete Antwort: {}", &[why]),
            OwnWords::Own(OpenCodeError::UnknownOption(id)) => tf("Der Agent kennt die Einstellung {} nicht.", &[id]),
            OwnWords::Own(OpenCodeError::Http(_)) => t("Der Agent ist nicht erreichbar.").to_string(),
        })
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

#[cfg(test)]
mod tests {
    use ide_core::explain::Explain;

    use super::*;

    #[test]
    fn a_failure_reads_in_the_users_words_and_the_servers_own_stay() {
        assert_eq!(
            SessionError::Timeout.explain(),
            "Die Sitzung hat nicht rechtzeitig geantwortet."
        );
        assert_eq!(
            SessionError::Own(OpenCodeError::Malformed("no id".into())).explain(),
            "Unerwartete Antwort: no id"
        );
        let refused = ServerError {
            status: 409,
            tag: None,
            message: "busy elsewhere".into(),
        };
        assert_eq!(
            SessionError::Own(OpenCodeError::Server(refused)).explain(),
            "OpenCode: busy elsewhere (409)"
        );
    }
}
