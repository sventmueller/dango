//! Why a settings or state file stays as it is.

use std::path::PathBuf;

/// Why a settings or state file is not written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locked {
    /// Written by a newer version of the app.
    Newer,
    /// Not a JSON object.
    Damaged,
    /// There, but not readable, such as without permission or on a failing disk.
    Unreadable,
}

/// The change of a file that stays as it is, inside the `io::Error` a refused write gives.
#[derive(Debug)]
pub(crate) struct StaysLocked {
    pub(crate) path: PathBuf,
    pub(crate) locked: Locked,
}

impl std::fmt::Display for StaysLocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} stays as it is: {:?}", self.path.display(), self.locked)
    }
}

impl std::error::Error for StaysLocked {}
