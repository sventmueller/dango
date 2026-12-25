//! What the installers of language servers and debug adapters share: their stages, their progress and why they fail.

use std::fmt;
use std::io;

use ide_process::Ending;

use crate::DownloadError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Downloading,
    /// Checking what was downloaded.
    Verifying,
    Unpacking,
    /// Running the installing program, such as `go install`.
    Running,
    Done,
}

/// What an installation reports while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Step(Step),
    /// Bytes downloaded so far.
    Bytes {
        done: u64,
        /// None when the size is not known.
        total: Option<u64>,
    },
    /// A line the installing program printed.
    Output(String),
}

#[derive(Debug)]
pub enum InstallError {
    /// The user cancelled it.
    Cancelled,
    /// A program it needs is not on the login shell's PATH, such as `go`, `node` or `npm`.
    Missing(&'static str),
    Failed {
        program: String,
        /// How it ended; `None` if it took too long.
        ending: Option<Ending>,
        /// What it printed to standard error.
        output: String,
    },
    /// The network failed or the release has no download for this Mac.
    Network(String),
    /// The download does not match the digest the release publishes.
    Checksum {
        /// Published.
        expected: String,
        /// Downloaded.
        actual: String,
    },
    /// The release publishes no digest, so the download cannot be checked.
    Unverifiable,
    /// The installed program does not start.
    Unusable(String),
    /// The user did not accept the license of the tool named here.
    Unlicensed(&'static str),
    /// Writing the tools folder failed.
    Io(io::Error),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstallError::Cancelled => f.write_str("the installation was cancelled"),
            InstallError::Missing(program) => write!(f, "{program} is not installed"),
            InstallError::Failed {
                program,
                ending,
                output,
            } => {
                write!(f, "{program} failed ({ending:?}): {}", output.trim())
            }
            InstallError::Network(why) => write!(f, "the download failed: {why}"),
            InstallError::Checksum { expected, actual } => {
                write!(f, "the download is damaged: expected {expected}, got {actual}")
            }
            InstallError::Unverifiable => f.write_str("the release publishes no digest to check the download against"),
            InstallError::Unusable(why) => write!(f, "the installed program does not start: {why}"),
            InstallError::Unlicensed(tool) => write!(f, "the license of {tool} is not accepted"),
            InstallError::Io(error) => write!(f, "the tools folder could not be written: {error}"),
        }
    }
}

impl ide_core::explain::Explain for InstallError {
    fn explain(&self) -> String {
        use splat_i18n::{t, tf};
        match self {
            InstallError::Cancelled => t("Die Installation wurde abgebrochen.").to_string(),
            InstallError::Missing(program) => tf("{} ist nicht installiert.", &[program]),
            InstallError::Failed {
                program, ending: None, ..
            } => tf("{} hat zu lange gebraucht und wurde beendet.", &[program]),
            InstallError::Failed { program, output, .. } => tf("{} ist fehlgeschlagen: {}", &[program, output.trim()]),
            InstallError::Network(why) => tf("Der Download ist fehlgeschlagen: {}", &[why]),
            InstallError::Checksum { .. } => {
                t("Der Download stimmt nicht mit seiner Prüfsumme überein und wurde verworfen").to_string()
            }
            InstallError::Unverifiable => {
                t("Das Release veröffentlicht keine Prüfsumme, gegen die sich der Download prüfen ließe.").to_string()
            }
            InstallError::Unusable(why) => tf("Das installierte Programm startet nicht: {}", &[why]),
            InstallError::Unlicensed(tool) => tf("Die Lizenz von {} ist noch nicht bestätigt.", &[tool]),
            InstallError::Io(error) => tf(
                "Der Ordner für Werkzeuge ließ sich nicht schreiben: {}",
                &[&error.explain()],
            ),
        }
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            InstallError::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for InstallError {
    fn from(error: io::Error) -> InstallError {
        InstallError::Io(error)
    }
}

impl From<DownloadError> for InstallError {
    fn from(error: DownloadError) -> InstallError {
        match error {
            DownloadError::Cancelled => InstallError::Cancelled,
            DownloadError::Network(error) => InstallError::Network(error.to_string()),
            error @ DownloadError::TooLarge(_) => InstallError::Network(error.to_string()),
            DownloadError::Io(error) => InstallError::Io(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::explain::Explain;

    fn every_error() -> Vec<InstallError> {
        vec![
            InstallError::Cancelled,
            InstallError::Missing("go"),
            InstallError::Failed {
                program: "npm".into(),
                ending: Some(Ending::Code(1)),
                output: " broken \n".into(),
            },
            InstallError::Failed {
                program: "npm".into(),
                ending: None,
                output: String::new(),
            },
            InstallError::Network("offline".into()),
            InstallError::Checksum {
                expected: "aa".into(),
                actual: "bb".into(),
            },
            InstallError::Unverifiable,
            InstallError::Unusable("exit 2".into()),
            InstallError::Unlicensed("Intelephense"),
            InstallError::Io(io::Error::other("disk full")),
        ]
    }

    #[test]
    fn every_failure_reads_for_the_log_and_for_the_user() {
        for error in every_error() {
            assert!(!error.to_string().is_empty(), "{error:?}");
            assert!(!error.explain().is_empty(), "{error:?}");
        }
        let failed = &every_error()[2];
        assert!(failed.to_string().ends_with(": broken"), "{failed}");
        assert!(failed.explain().contains("broken"));
        assert!(every_error()[3].explain().contains("npm"));
    }

    #[test]
    fn only_a_failed_write_has_a_source() {
        use std::error::Error;
        for error in every_error() {
            assert_eq!(
                error.source().is_some(),
                matches!(error, InstallError::Io(_)),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_download_failure_becomes_the_installation_failure_it_causes() {
        assert!(matches!(
            InstallError::from(DownloadError::Cancelled),
            InstallError::Cancelled
        ));
        assert!(matches!(
            InstallError::from(DownloadError::Network(io::Error::other("down"))),
            InstallError::Network(why) if why.contains("down")
        ));
        assert!(matches!(
            InstallError::from(DownloadError::TooLarge(9)),
            InstallError::Network(_)
        ));
        assert!(matches!(
            InstallError::from(DownloadError::Io(io::Error::other("full"))),
            InstallError::Io(_)
        ));
        assert!(matches!(
            InstallError::from(io::Error::other("full")),
            InstallError::Io(_)
        ));
    }
}
