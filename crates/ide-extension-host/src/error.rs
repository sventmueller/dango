//! Why an extension or its colours are not there.

use std::fmt;
use std::io;
use std::time::Duration;

use ide_extension_wire::Failure;

/// Why something asked of an extension did not happen.
#[derive(Debug)]
pub enum Error {
    /// The user did not trust the folder, so no code of an extension runs for it (E22).
    Untrusted,
    /// The workspace lies on a server, where no code of extensions runs (E553).
    Remote,
    /// The package holds no such file.
    Missing(String),
    /// A file of the package or of the extension's folder could not be read or made.
    Io(io::Error),
    /// The extension or grammar failed, with its own words where it has some.
    Extension(Failure),
    /// The user refused the program the extension wants to start, or it cannot be started.
    Program {
        program: String,
        why: String,
    },
    Service(ServiceError),
    /// It was stopped, as after a right was withdrawn.
    Stopped,
}

/// Why the service that runs extensions is not there.
#[derive(Debug)]
pub enum ServiceError {
    Start(io::Error),
    /// It ended by itself during the call.
    Crashed,
    /// It was ended for a call that took longer than it may.
    TooSlow,
    /// It was ended for taking more memory than it may.
    TooMuchMemory,
    /// It ended several times and starts again after this time.
    Resting(Duration),
    /// The grammar brought the service down twice and is not loaded again.
    Blocked,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Untrusted => f.write_str("the folder is not trusted"),
            Error::Remote => f.write_str("extensions do not run on a remote workspace"),
            Error::Missing(what) => write!(f, "the extension has no {what}"),
            Error::Io(error) => write!(f, "a file of the extension failed: {error}"),
            Error::Extension(failure) => write!(f, "the extension failed: {failure}"),
            Error::Program { program, why } => write!(f, "{program} cannot be started: {why}"),
            Error::Service(error) => error.fmt(f),
            Error::Stopped => f.write_str("the extension was stopped"),
        }
    }
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServiceError::Start(error) => write!(f, "the extension service did not start: {error}"),
            ServiceError::Crashed => f.write_str("the extension service ended unexpectedly"),
            ServiceError::TooSlow => f.write_str("the extension took too long"),
            ServiceError::TooMuchMemory => f.write_str("the extension took too much memory"),
            ServiceError::Resting(time) => {
                write!(f, "the extension service starts again in {} s", time.as_secs() + 1)
            }
            ServiceError::Blocked => f.write_str("the grammar failed twice and is not used any more"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(error) | Error::Service(ServiceError::Start(error)) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Error {
        Error::Io(error)
    }
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Error {
        Error::Extension(failure)
    }
}

impl From<ServiceError> for Error {
    fn from(error: ServiceError) -> Error {
        Error::Service(error)
    }
}

/// Why the app did not do what an extension asked for, in words the extension hands on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reason(pub(crate) String);

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Reason {}

impl Reason {
    /// The reason any error gives.
    pub(crate) fn of(error: impl fmt::Display) -> Reason {
        Reason(error.to_string())
    }
}

impl From<&str> for Reason {
    fn from(text: &str) -> Reason {
        Reason(text.to_string())
    }
}

impl From<io::Error> for Reason {
    fn from(error: io::Error) -> Reason {
        Reason::of(error)
    }
}
