//! Why a command of `ide-server` failed, as it prints it on standard error.

use std::fmt;
use std::io;
use std::path::PathBuf;

use ide_server::grant::GrantError;
use ide_server::{CallError, ConnectError};

#[derive(Debug)]
pub(crate) enum CliError {
    /// The words after the program are not a command it takes; how to use it.
    Usage(&'static str),
    /// No server answered the connection, or one of another version did.
    NoServer(ConnectError),
    /// No server answered at its socket.
    NoSocket(io::Error),
    /// A call to the server got no answer.
    Call(CallError),
    /// The server refused, with its reason.
    Refused(String),
    /// The server answered with something other than what was asked for.
    Unexpected,
    /// The server asked to end did not end in time.
    NotEnded,
    /// The server made no device for the iPhone.
    Grant(GrantError),
    /// Standard input or what is printed is not the JSON the command needs.
    Json(serde_json::Error),
    /// The file at the path could not be written or removed.
    File(PathBuf, io::Error),
    /// `systemctl --user` did not enable the server's unit.
    NotEnabled,
    /// Reading, listening or starting a process failed.
    Io(io::Error),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::Usage(usage) => f.write_str(usage),
            CliError::NoServer(error) if error.is_of_another_version() => error.fmt(f),
            CliError::NoServer(error) => write!(f, "no server answers: {error}"),
            CliError::NoSocket(error) => write!(f, "no server answers: {error}"),
            CliError::Call(error) => error.fmt(f),
            CliError::Refused(reason) => f.write_str(reason),
            CliError::Unexpected => f.write_str("unexpected answer"),
            CliError::NotEnded => f.write_str("the server did not end"),
            CliError::Grant(error) => error.fmt(f),
            CliError::Json(error) => error.fmt(f),
            CliError::File(path, error) => write!(f, "{}: {error}", path.display()),
            CliError::NotEnabled => f.write_str("systemctl --user could not enable the server"),
            CliError::Io(error) => error.fmt(f),
        }
    }
}

impl CliError {
    /// Whether a server runs that cannot talk to this program for its version, so starting or awaiting one is in vain.
    pub(crate) fn is_of_another_version(&self) -> bool {
        matches!(self, CliError::NoServer(error) if error.is_of_another_version())
    }
}

impl std::error::Error for CliError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CliError::NoServer(error) => Some(error),
            CliError::NoSocket(error) | CliError::File(_, error) | CliError::Io(error) => Some(error),
            CliError::Call(error) => Some(error),
            CliError::Grant(error) => Some(error),
            CliError::Json(error) => Some(error),
            CliError::Usage(_)
            | CliError::Refused(_)
            | CliError::Unexpected
            | CliError::NotEnded
            | CliError::NotEnabled => None,
        }
    }
}

impl From<CallError> for CliError {
    fn from(error: CallError) -> CliError {
        CliError::Call(error)
    }
}

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> CliError {
        CliError::Io(error)
    }
}

impl From<GrantError> for CliError {
    fn from(error: GrantError) -> CliError {
        CliError::Grant(error)
    }
}

impl From<serde_json::Error> for CliError {
    fn from(error: serde_json::Error) -> CliError {
        CliError::Json(error)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use super::*;

    fn json_error() -> serde_json::Error {
        serde_json::from_str::<u8>("x").unwrap_err()
    }

    #[test]
    fn each_error_prints_one_line_naming_what_went_wrong() {
        let refused = io::Error::new(io::ErrorKind::ConnectionRefused, "refused");
        let cases = [
            (
                CliError::Usage("usage: ide-server run"),
                "usage: ide-server run".to_string(),
            ),
            (CliError::NoSocket(refused), "no server answers: refused".to_string()),
            (CliError::Refused("busy".into()), "busy".to_string()),
            (CliError::Unexpected, "unexpected answer".to_string()),
            (CliError::NotEnded, "the server did not end".to_string()),
            (
                CliError::NotEnabled,
                "systemctl --user could not enable the server".to_string(),
            ),
            (
                CliError::File(PathBuf::from("/tmp/unit"), io::Error::other("denied")),
                "/tmp/unit: denied".to_string(),
            ),
            (CliError::from(io::Error::other("closed")), "closed".to_string()),
            (CliError::from(json_error()), json_error().to_string()),
        ];
        for (error, line) in cases {
            assert_eq!(error.to_string(), line);
            assert!(!error.to_string().contains('\n'), "{error:?}");
        }
    }

    #[test]
    fn a_wrapped_error_keeps_its_cause_and_a_plain_one_has_none() {
        assert!(CliError::from(io::Error::other("closed")).source().is_some());
        assert!(CliError::from(json_error()).source().is_some());
        assert!(
            CliError::File(PathBuf::from("/x"), io::Error::other("gone"))
                .source()
                .is_some()
        );
        for plain in [
            CliError::Usage("usage"),
            CliError::Refused("no".into()),
            CliError::Unexpected,
            CliError::NotEnded,
            CliError::NotEnabled,
        ] {
            assert!(plain.source().is_none(), "{plain:?}");
        }
    }
}
