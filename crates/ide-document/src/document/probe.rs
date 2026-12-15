//! A look at a document's file from another thread.

use std::io;
use std::path::PathBuf;

use splat_file_state::{Fingerprint, Stamp};

use crate::disk::{self, FileContent};

/// What the document knows of its file, to look at the file from another thread.
#[derive(Debug, Clone, PartialEq)]
pub struct DiskProbe {
    pub(super) path: PathBuf,
    pub(super) stamp: Stamp,
    pub(super) fingerprint: Fingerprint,
    /// The encoding the user chose for the file, which a changed file is read in again.
    pub(super) charset: Option<crate::charset::Charset>,
}

impl DiskProbe {
    /// Looks at the file: the date and size decide whether to read it, the content whether it changed.
    pub fn check(&self) -> io::Result<DiskCheck> {
        let now = disk::stamp(&self.path);
        if now == self.stamp {
            return Ok(DiskCheck::Unchanged);
        }
        let content = match FileContent::read_as(&self.path, self.charset) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(DiskCheck::Missing),
            Err(error) => return Err(error),
        };
        if content.fingerprint == self.fingerprint {
            Ok(DiskCheck::Touched(content.stamp))
        } else {
            Ok(DiskCheck::Changed(content))
        }
    }
}

/// What a look at the file found.
#[derive(Debug, Clone)]
pub enum DiskCheck {
    /// The file has the date and size it had.
    Unchanged,
    /// The file holds what it held, under a new date.
    Touched(Stamp),
    /// The file holds something else.
    Changed(FileContent),
    /// There is no file at the path.
    Missing,
}
