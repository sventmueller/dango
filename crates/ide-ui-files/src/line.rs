//! The rows of the folder tree, as the outline view knows them.

use std::path::PathBuf;

/// What a row of the tree stands for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Line {
    Entry(PathBuf),
    /// The spinner in the folder it names, whose entries are still being read.
    Reading(PathBuf),
}

impl Line {
    pub(crate) fn entry(self) -> Option<PathBuf> {
        match self {
            Line::Entry(path) => Some(path),
            Line::Reading(_) => None,
        }
    }
}
