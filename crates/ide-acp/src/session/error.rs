//! Why a session cannot do what was asked, and how it reads, for logs and for the user.

use ide_agent_core::{ErrorKind, FailureKind, PathFailure};

/// Why a session cannot do what was asked. A sign-in the agent wants before it opens a session has its methods in
/// the capabilities.
pub type SessionError = ide_agent_core::SessionError<AcpError>;

/// What only an ACP session fails with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcpError {
    /// The agent, by name, cannot skip the project's configuration and the workspace is not trusted (E22).
    Untrusted(String),
    /// The agent speaks a protocol version this build does not.
    Version(u16),
    /// The agent answered a request with an error.
    Agent(String),
    /// The agent did not answer this request in time.
    Timeout(&'static str),
}

impl PathFailure for AcpError {
    fn describe(error: &SessionError, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match error {
            SessionError::NotFound(path) => write!(f, "{} is not there", path.display()),
            SessionError::NotStarted(why) => write!(f, "the agent did not start: {why}"),
            SessionError::SignIn(_) => write!(f, "the agent asks for a sign-in"),
            SessionError::UnknownRequest(id) => write!(f, "no request {id} waits for an answer"),
            SessionError::Busy => f.write_str("a turn is starting"),
            SessionError::Timeout => f.write_str("the agent did not answer in time"),
            SessionError::Closed => write!(f, "the session has ended"),
            SessionError::Own(AcpError::Untrusted(name)) => write!(f, "{name} would load the project's configuration"),
            SessionError::Own(AcpError::Version(v)) => write!(f, "the agent speaks protocol version {v}"),
            SessionError::Own(AcpError::Agent(why)) => write!(f, "{why}"),
            SessionError::Own(AcpError::Timeout(method)) => write!(f, "the agent did not answer {method} in time"),
        }
    }

    fn explain(error: &SessionError) -> String {
        use splat_i18n::{t, tf};
        match error {
            SessionError::NotFound(path) => tf("{} wurde nicht gefunden.", &[&path.display().to_string()]),
            SessionError::NotStarted(why) => tf("Der Agent ist nicht gestartet: {}", &[&why.to_string()]),
            SessionError::SignIn(_) => t("Der Agent verlangt eine Anmeldung.").to_string(),
            SessionError::UnknownRequest(_) => t("Diese Anfrage wartet nicht mehr auf eine Antwort.").to_string(),
            SessionError::Busy => t("Der Agent arbeitet noch.").to_string(),
            SessionError::Timeout => t("Die Sitzung hat nicht rechtzeitig geantwortet.").to_string(),
            SessionError::Closed => t("Die Sitzung ist beendet.").to_string(),
            SessionError::Own(AcpError::Untrusted(name)) => {
                tf("{} startet nur in einem vertrauten Arbeitsbereich.", &[name])
            }
            SessionError::Own(AcpError::Version(version)) => tf(
                "Der Agent spricht die Protokollversion {}, diese App Version 1",
                &[&version.to_string()],
            ),
            SessionError::Own(AcpError::Agent(why)) => why.clone(),
            SessionError::Own(AcpError::Timeout(method)) => {
                tf("Der Agent hat auf {} nicht rechtzeitig geantwortet.", &[method])
            }
        }
    }

    fn kind(&self) -> FailureKind {
        match self {
            AcpError::Version(version) => FailureKind::Version(*version),
            AcpError::Untrusted(_) | AcpError::Agent(_) | AcpError::Timeout(_) => FailureKind::Other,
        }
    }

    fn error_kind(&self) -> ErrorKind {
        match self {
            AcpError::Timeout(_) => ErrorKind::Timeout,
            AcpError::Agent(_) => ErrorKind::Refused,
            AcpError::Untrusted(_) | AcpError::Version(_) => ErrorKind::Failed,
        }
    }
}
