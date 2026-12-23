//! What changed on disk below a project folder, as its watcher reports it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Files one report names; beyond them only their folders are reported.
pub(crate) const MAX_FILES: usize = 10_000;

/// How a file changed, as far as it can be told once the report is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChange {
    /// It appeared, also by a rename.
    Created,
    /// Its content or metadata changed.
    Changed,
    /// It is gone, also by a rename.
    Deleted,
}

/// What changed in one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Folders whose entries changed: something in them appeared, went, was renamed or written.
    pub dirs: BTreeSet<PathBuf>,
    /// Folders that appeared as a whole, created or moved in, whose content may have come without events of its own.
    pub subtrees: BTreeSet<PathBuf>,
    /// An ignore file changed, so any folder may now show or hide other entries.
    pub(crate) rules_changed: bool,
    /// Something in a `.git` folder changed, such as the branch, the index or a ref.
    pub git_changed: bool,
    /// The files that changed, outside `.git`, up to `MAX_FILES` of them; folders are not listed here.
    pub files: BTreeMap<PathBuf, FileChange>,
}

impl Changes {
    /// The files that are all that changed, for a git status of only them (E363); `None` when a folder came or
    /// changed on its own, ignore rules changed, something under `.git` changed or more files changed than are listed.
    pub fn only_files(&self) -> Option<Vec<PathBuf>> {
        if self.git_changed || self.rules_changed || !self.subtrees.is_empty() || self.files.len() >= MAX_FILES {
            return None;
        }
        let unnamed = self
            .dirs
            .iter()
            .any(|dir| !self.files.keys().any(|file| file.parent() == Some(dir.as_path())));
        (!unnamed).then(|| self.files.keys().cloned().collect())
    }
}

/// Why the watcher can no longer say what changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RescanReason {
    /// The system dropped events or asked for the folders to be scanned again.
    Dropped,
    /// More changed at once than the watcher keeps track of.
    Overflow,
    /// The stream of events failed.
    Failed(String),
}

/// A report from the watcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    /// These folders changed.
    Changed(Changes),
    /// Events were missed: whatever was read from disk must be read again.
    Rescan(RescanReason),
}
