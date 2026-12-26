//! Why a session cannot do what was asked, and how it reads, for logs and for the user.

use ide_agent_core::{ErrorKind, FailureKind, PathFailure};
use ide_core::explain::Explain;

use crate::control::ControlError;

/// Why a session cannot do what was asked. The CLI's sign-in failure carries its words: the user signs in by running
/// `claude` in a terminal, never through the app.
pub type SessionError = ide_agent_core::SessionError<ClaudeError>;

/// What only a Claude session fails with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaudeError {
    /// The CLI refused a guarded rewind (`Launch::rewind`) and ended; the same rewind fails again, so the session is
    /// resumed without `resume_at`, `resume_drops_turn` and `fork_session`.
    RewindRejected(String),
    /// The CLI stopped reading what the app writes to it.
    Congested,
    /// A control request whose answer nobody waits for, such as stopping the turn, did not go through.
    Control(ControlError),
}

/// Reports that `what` failed with `error`, unless only the session is over, which its own end tells.
pub(super) fn report(what: &str, error: &SessionError) {
    if !matches!(
        error,
        SessionError::Closed | SessionError::Own(ClaudeError::Control(ControlError::Closed))
    ) {
        ide_core::diag::report(&format!("claude: {what}"), error);
    }
}

impl PathFailure for ClaudeError {
    fn describe(error: &SessionError, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match error {
            SessionError::NotFound(path) => write!(f, "{} not found", path.display()),
            SessionError::NotStarted(why) => write!(f, "claude did not start: {why}"),
            SessionError::SignIn(why) => {
                write!(
                    f,
                    "sign in by running claude in a terminal: {}",
                    why.as_deref().unwrap_or_default()
                )
            }
            SessionError::UnknownRequest(id) => write!(f, "no request {id} waits for an answer"),
            SessionError::Busy => f.write_str("a turn is starting"),
            SessionError::Timeout => write!(f, "{}", ControlError::Timeout),
            SessionError::Closed => f.write_str("the claude process has ended"),
            SessionError::Own(ClaudeError::RewindRejected(why)) => write!(f, "the rewind was refused: {why}"),
            SessionError::Own(ClaudeError::Congested) => f.write_str("the claude process does not read its input"),
            SessionError::Own(ClaudeError::Control(error)) => write!(f, "{error}"),
        }
    }

    fn explain(error: &SessionError) -> String {
        use splat_i18n::{t, tf};
        match error {
            SessionError::NotFound(path) => tf("{} wurde nicht gefunden.", &[&path.display().to_string()]),
            SessionError::NotStarted(why) => tf("Claude Code ist nicht gestartet: {}", &[&why.to_string()]),
            SessionError::SignIn(why) => tf(
                "Melde dich an, indem du claude im Terminal startest: {}",
                &[why.as_deref().unwrap_or_default()],
            ),
            SessionError::UnknownRequest(_) => t("Diese Anfrage wartet nicht mehr auf eine Antwort.").to_string(),
            SessionError::Busy => t("Der Agent arbeitet noch.").to_string(),
            SessionError::Timeout => ControlError::Timeout.explain(),
            SessionError::Closed => t("Claude Code ist beendet.").to_string(),
            SessionError::Own(ClaudeError::RewindRejected(why)) => {
                tf("Claude Code hat das Zurückspulen abgelehnt: {}", &[why])
            }
            SessionError::Own(ClaudeError::Congested) => t("Claude Code liest seine Eingabe nicht mehr.").to_string(),
            SessionError::Own(ClaudeError::Control(error)) => error.explain(),
        }
    }

    fn kind(&self) -> FailureKind {
        match self {
            ClaudeError::RewindRejected(why) => FailureKind::RewindRejected(why.clone()),
            ClaudeError::Congested | ClaudeError::Control(_) => FailureKind::Other,
        }
    }

    fn error_kind(&self) -> ErrorKind {
        match self {
            ClaudeError::Control(ControlError::Closed) => ErrorKind::Closed,
            ClaudeError::Control(ControlError::Timeout) => ErrorKind::Timeout,
            ClaudeError::Control(ControlError::Refused(_)) => ErrorKind::Refused,
            _ => ErrorKind::Failed,
        }
    }

    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ClaudeError::Control(error) => Some(error),
            ClaudeError::RewindRejected(_) | ClaudeError::Congested => None,
        }
    }
}
