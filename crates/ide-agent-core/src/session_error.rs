//! Why a path's session cannot do what was asked: the failures every path shares, each with the cause that brought
//! it, and what only one path fails with, in that path's own words.

use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use ide_core::explain::Explain;

use crate::error::ErrorKind;
use crate::event::{Failure, FailureKind};

/// The error underneath a failure, kept for the diagnosis; it reads as that error does.
#[derive(Debug, Clone)]
pub struct Cause(Arc<dyn Error + Send + Sync>);

impl Cause {
    pub fn new(error: impl Error + Send + Sync + 'static) -> Cause {
        Cause(Arc::new(error))
    }

    /// A cause that is only words, where nothing underneath raised an error.
    pub fn said(words: impl Into<String>) -> Cause {
        Cause::new(Said(words.into()))
    }

    /// The error underneath.
    pub fn error(&self) -> &(dyn Error + Send + Sync + 'static) {
        self.0.as_ref()
    }
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Two causes are alike when they read alike, as the errors underneath compare by nothing else.
impl PartialEq for Cause {
    fn eq(&self, other: &Cause) -> bool {
        self.to_string() == other.to_string()
    }
}

impl Eq for Cause {}

impl From<std::io::Error> for Cause {
    fn from(error: std::io::Error) -> Cause {
        Cause::new(error)
    }
}

impl From<String> for Cause {
    fn from(words: String) -> Cause {
        Cause::said(words)
    }
}

impl From<&str> for Cause {
    fn from(words: &str) -> Cause {
        Cause::said(words)
    }
}

#[derive(Debug)]
struct Said(String);

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for Said {}

/// Why the agent's process did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    NotFound(PathBuf),
    Start(Cause),
}

/// Why a session of a path cannot do what was asked; `X` holds what only that path fails with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError<X> {
    NotFound(PathBuf),
    /// The process or its session did not start.
    NotStarted(Cause),
    /// The agent wants a sign-in before a turn can run; its own words, where it gave any.
    SignIn(Option<String>),
    /// No request with this id waits for this kind of answer.
    UnknownRequest(String),
    /// A turn is being started; a message can follow once it runs.
    Busy,
    Timeout,
    /// The session has ended or has not opened yet.
    Closed,
    Own(X),
}

/// What only one path fails with, and the path's words for every [`SessionError`] of it.
pub trait PathFailure: fmt::Debug + Sized {
    /// The log words for `error`.
    fn describe(error: &SessionError<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result;

    /// The user's words for `error`.
    fn explain(error: &SessionError<Self>) -> String;

    /// What this failure means for the one who started the session.
    fn kind(&self) -> FailureKind {
        FailureKind::Other
    }

    /// What kind of failure it is when a call of the session returns it.
    fn error_kind(&self) -> ErrorKind {
        ErrorKind::Failed
    }

    /// Whether the agent lacks what was asked, so the UI greys it out instead of reporting an error.
    fn is_unsupported(&self) -> bool {
        false
    }

    /// The error underneath, where one is kept.
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        None
    }
}

impl<X: PathFailure> SessionError<X> {
    /// Whether the agent lacks what was asked: an older release, or a call it does not know.
    pub fn is_unsupported(&self) -> bool {
        matches!(self, SessionError::Own(own) if own.is_unsupported())
    }
}

/// The user's words for a failure every path shares, or `own` of one the path has words of its own for.
pub fn explain_shared<X>(error: &SessionError<X>, own: impl FnOnce(OwnWords<'_, X>) -> String) -> String {
    use splat_i18n::{t, tf};
    match error {
        SessionError::NotFound(path) => tf("{} wurde nicht gefunden.", &[&path.display().to_string()]),
        SessionError::NotStarted(why) => tf("Der Agent ist nicht gestartet: {}", &[&why.to_string()]),
        SessionError::UnknownRequest(_) => t("Diese Anfrage wartet nicht mehr auf eine Antwort.").to_string(),
        SessionError::Busy => t("Der Agent arbeitet noch.").to_string(),
        SessionError::Timeout => t("Die Sitzung hat nicht rechtzeitig geantwortet.").to_string(),
        SessionError::Closed => t("Die Sitzung ist beendet.").to_string(),
        SessionError::SignIn(why) => own(OwnWords::SignIn(why.as_deref())),
        SessionError::Own(error) => own(OwnWords::Own(error)),
    }
}

/// What [`explain_shared`] leaves to the path.
pub enum OwnWords<'a, X> {
    /// The sign-in the agent wants, with its own words, where it gave any.
    SignIn(Option<&'a str>),
    Own(&'a X),
}

impl<X> From<StartError> for SessionError<X> {
    fn from(error: StartError) -> SessionError<X> {
        match error {
            StartError::NotFound(path) => SessionError::NotFound(path),
            StartError::Start(cause) => SessionError::NotStarted(cause),
        }
    }
}

impl<X: PathFailure> fmt::Display for SessionError<X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        X::describe(self, f)
    }
}

impl<X: PathFailure> Explain for SessionError<X> {
    fn explain(&self) -> String {
        X::explain(self)
    }
}

impl<X: PathFailure> Error for SessionError<X> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            SessionError::NotStarted(cause) => Some(cause.0.as_ref()),
            SessionError::Own(own) => own.source(),
            _ => None,
        }
    }
}

impl<X: PathFailure> Failure for SessionError<X> {
    fn kind(&self) -> FailureKind {
        match self {
            SessionError::NotFound(_) => FailureKind::NotFound,
            SessionError::NotStarted(cause) => FailureKind::Start(cause.to_string()),
            SessionError::SignIn(why) => FailureKind::SignIn(why.clone()),
            SessionError::Own(own) => own.kind(),
            SessionError::UnknownRequest(_) | SessionError::Busy | SessionError::Timeout | SessionError::Closed => {
                FailureKind::Other
            }
        }
    }

    fn error_kind(&self) -> ErrorKind {
        match self {
            SessionError::Busy => ErrorKind::Busy,
            SessionError::Closed => ErrorKind::Closed,
            SessionError::Timeout => ErrorKind::Timeout,
            SessionError::Own(own) => own.error_kind(),
            SessionError::NotFound(_) | SessionError::NotStarted(_) | SessionError::SignIn(_) => ErrorKind::Failed,
            SessionError::UnknownRequest(_) => ErrorKind::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Extra {
        Refused(String),
    }

    impl PathFailure for Extra {
        fn describe(error: &SessionError<Extra>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match error {
                SessionError::NotStarted(why) => write!(f, "did not start: {why}"),
                SessionError::Own(Extra::Refused(why)) => f.write_str(why),
                other => write!(f, "{other:?}"),
            }
        }

        fn explain(error: &SessionError<Extra>) -> String {
            format!("explained: {error}")
        }

        fn error_kind(&self) -> ErrorKind {
            ErrorKind::Refused
        }

        fn is_unsupported(&self) -> bool {
            true
        }
    }

    #[test]
    fn a_start_failure_keeps_the_error_underneath() {
        let io = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "no access");
        let error: SessionError<Extra> = StartError::Start(Cause::new(io)).into();
        assert_eq!(error.to_string(), "did not start: no access");
        assert_eq!(error.explain(), "explained: did not start: no access");
        assert_eq!(error.kind(), FailureKind::Start("no access".into()));
        let source = error.source().expect("the cause");
        let io = source.downcast_ref::<std::io::Error>().expect("the io error");
        assert_eq!(io.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(
            error,
            SessionError::NotStarted("no access".into()),
            "causes compare by their words"
        );
        let missing: SessionError<Extra> = StartError::NotFound("/x".into()).into();
        assert_eq!(missing.kind(), FailureKind::NotFound);
    }

    #[test]
    fn the_shared_failures_and_the_paths_own_have_their_kinds() {
        assert_eq!(SessionError::<Extra>::Busy.error_kind(), ErrorKind::Busy);
        assert_eq!(SessionError::<Extra>::Closed.error_kind(), ErrorKind::Closed);
        assert_eq!(SessionError::<Extra>::Timeout.error_kind(), ErrorKind::Timeout);
        assert_eq!(SessionError::<Extra>::SignIn(None).kind(), FailureKind::SignIn(None));
        let own = SessionError::<Extra>::Own(Extra::Refused("no".into()));
        assert_eq!(own.to_string(), "no");
        assert_eq!((own.error_kind(), own.kind()), (ErrorKind::Refused, FailureKind::Other));
        assert!(own.is_unsupported() && !SessionError::<Extra>::Closed.is_unsupported());
    }
}
