//! Why a package was not read, installed or found.

use std::fmt;
use std::io;

use ide_net::DownloadError;
use ide_net::install::InstallError;

use crate::id::Key;
use crate::kind::Kind;

/// Why something about extensions failed. The words of its `Display` are for logs; the app words each case itself.
#[derive(Debug)]
pub enum Error {
    /// The user cancelled it.
    Cancelled,
    /// The network or the service failed.
    Network(io::Error),
    /// The archive or folder is refused as unsafe or past the limits, in a whole sentence.
    Refused(String),
    /// Neither manifest is there, so it is no extension.
    NotAPackage,
    /// The manifest cannot be read, with the reason.
    Manifest(String),
    /// The package's format is newer than this app knows (R200).
    TooNew {
        /// The version of the format it names.
        schema: u64,
    },
    /// What arrived is another extension or version than was asked for.
    Mismatch {
        /// Asked for.
        expected: String,
        /// In the package.
        found: String,
    },
    /// The package holds nothing this app uses, but these.
    NothingUsable(Vec<Kind>),
    /// The package comes from its sources and lacks the files its author builds, such as grammars.
    NotBuilt(Vec<String>),
    /// Everything the app could use of it is broken; what is wrong with the first file.
    Unreadable(String),
    /// The installed files are not those that were installed.
    Damaged(Key),
    /// No such version is installed.
    NotInstalled(String),
    /// Another app or task keeps the store locked for too long.
    Busy,
    /// The text is no address of a repository that can be loaded.
    Address,
    /// There is no git on this Mac.
    GitMissing,
    /// git failed, with what it said.
    Git(String),
    /// Reading or writing a file failed, as on a full disk.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Cancelled => f.write_str("it was cancelled"),
            Error::Network(error) => write!(f, "the network failed: {error}"),
            Error::Refused(why) => f.write_str(why),
            Error::NotAPackage => f.write_str("there is no extension.toml or extension.json"),
            Error::Manifest(why) => write!(f, "the manifest cannot be read: {why}"),
            Error::TooNew { schema } => write!(f, "the package has the newer format {schema}"),
            Error::Mismatch { expected, found } => write!(f, "expected {expected}, but the package is {found}"),
            Error::NothingUsable(kinds) => write!(f, "nothing in the package is used here, only {kinds:?}"),
            Error::NotBuilt(files) => write!(f, "the package lacks built files: {}", files.join(", ")),
            Error::Unreadable(why) => write!(f, "nothing in the package can be read: {why}"),
            Error::Damaged(key) => write!(f, "the files of {key} have changed since it was installed"),
            Error::NotInstalled(what) => write!(f, "{what} is not installed"),
            Error::Busy => f.write_str("another app keeps the extensions locked"),
            Error::Address => f.write_str("this is no address of a git repository"),
            Error::GitMissing => f.write_str("git is not installed"),
            Error::Git(output) => write!(f, "git failed: {output}"),
            Error::Io(error) => write!(f, "a file could not be read or written: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Network(error) | Error::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Error {
        Error::Io(error)
    }
}

impl From<DownloadError> for Error {
    fn from(error: DownloadError) -> Error {
        match error {
            DownloadError::Cancelled => Error::Cancelled,
            DownloadError::Network(error) => Error::Network(error),
            DownloadError::TooLarge(limit) => Error::Refused(format!("the archive is larger than {limit} bytes")),
            DownloadError::Io(error) => Error::Io(error),
        }
    }
}

/// The errors of unpacking, which speaks as an installer.
impl From<InstallError> for Error {
    fn from(error: InstallError) -> Error {
        match error {
            InstallError::Cancelled => Error::Cancelled,
            InstallError::Io(error) => Error::Io(error),
            InstallError::Unusable(why) => Error::Refused(why),
            other => Error::Refused(other.to_string()),
        }
    }
}
