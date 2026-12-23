//! One command of the history: as the shell ran it, and as the memory keeps it.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::redact::redact;

/// One command as the shell ran it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub line: String,
    /// The folder it ran in.
    pub folder: PathBuf,
    /// The branch of the folder's repository.
    pub branch: Option<String>,
    /// The command before it in the same session.
    pub previous: Option<String>,
    /// How it ended.
    pub exit_code: Option<i32>,
    /// When it started, in seconds since 1970.
    pub started: u64,
}

impl Entry {
    /// The entry with the secrets of its line and of the command before it masked.
    pub(crate) fn masked(mut self) -> Entry {
        if let Some(line) = masked(&self.line) {
            self.line = line;
        }
        if let Some(previous) = self.previous.as_deref().and_then(masked) {
            self.previous = Some(previous);
        }
        self
    }
}

/// `text` with its secrets masked, if it holds any.
pub(crate) fn masked(text: &str) -> Option<String> {
    match redact(text) {
        Cow::Owned(masked) => Some(masked),
        Cow::Borrowed(_) => None,
    }
}

/// One command as the memory keeps it, its strings shared with every other run that has the same.
#[derive(Debug, Clone)]
pub(crate) struct Run {
    pub(crate) line: Arc<str>,
    pub(crate) folder: Arc<Path>,
    pub(crate) branch: Option<Arc<str>>,
    pub(crate) previous: Option<Arc<str>>,
    pub(crate) exit_code: Option<i32>,
    pub(crate) started: u64,
}

impl Run {
    /// The command it followed, if it ended well, as what comes next is learnt from.
    pub(crate) fn follows(&self) -> Option<&Arc<str>> {
        self.previous
            .as_ref()
            .filter(|_| self.exit_code.is_none_or(|code| code == 0))
    }

    pub(crate) fn entry(&self) -> Entry {
        Entry {
            line: self.line.to_string(),
            folder: self.folder.to_path_buf(),
            branch: self.branch.as_deref().map(str::to_string),
            previous: self.previous.as_deref().map(str::to_string),
            exit_code: self.exit_code,
            started: self.started,
        }
    }
}
