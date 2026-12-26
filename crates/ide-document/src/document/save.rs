//! Saving a document: the job that writes its text on another thread, to the disk here or, for a file of a remote
//! workspace's copy, through the store of its server (E211), and what the document takes from a finished save.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::stamp::Stamp;
use splat_file_state::{FileFormat, Fingerprint};

use super::{Document, OnDisk, Revision, agreeing, fresh_generation};
use crate::charset::{Charset, Unmappable};
use crate::disk::{self, Expected, Pause, ReadOnly, WriteError};
use crate::store::{self, Checksum, Store, StoreError};
use crate::text::Text;

/// What a save does when another program changed the file since the document last read or wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangedOnDisk {
    /// Refuses to save.
    Refuse,
    /// Refuses to save, also a file that is gone, which `Refuse` writes anew.
    RefuseGone,
    /// Saves over the other program's change.
    Overwrite,
}

/// Why a save did not happen.
#[derive(Debug)]
pub enum SaveError {
    /// The document has no file yet.
    NoPath,
    /// The document may not be saved.
    ReadOnly(ReadOnly),
    /// Another program changed the file since the document last read or wrote it, here or on the server.
    ChangedOnDisk,
    /// The encoding the user chose for the file cannot write a character of the text (E346).
    Unmappable(Unmappable),
    /// The volume or the server refused.
    Io(io::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::NoPath => formatter.write_str("the document has no file"),
            SaveError::ReadOnly(why) => write!(formatter, "the document is read-only: {why:?}"),
            SaveError::ChangedOnDisk => formatter.write_str("the file changed on disk"),
            SaveError::Unmappable(found) => write!(
                formatter,
                "{} cannot write {:?}",
                found.charset.label(),
                found.character
            ),
            SaveError::Io(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SaveError::Io(error) => Some(error),
            SaveError::NoPath | SaveError::ReadOnly(_) | SaveError::ChangedOnDisk | SaveError::Unmappable(_) => None,
        }
    }
}

impl From<StoreError> for SaveError {
    fn from(error: StoreError) -> SaveError {
        match error {
            StoreError::Changed => SaveError::ChangedOnDisk,
            StoreError::Io(error) => SaveError::Io(error),
        }
    }
}

impl From<WriteError> for SaveError {
    fn from(error: WriteError) -> SaveError {
        match error {
            WriteError::Changed => SaveError::ChangedOnDisk,
            WriteError::Io(error) => SaveError::Io(error),
        }
    }
}

/// What the file held when the document last looked.
#[derive(Debug, Clone, Copy)]
struct Known {
    file: Expected,
    /// `None` for a file that was gone, which a server is to write anew.
    checksum: Option<Checksum>,
}

/// A save under way, with the text it writes, so the writing can happen on another thread while editing goes on.
#[derive(Clone)]
pub struct SaveJob {
    path: PathBuf,
    text: Text,
    format: FileFormat,
    charset: Option<Charset>,
    revision: Revision,
    /// What the file held when the document last looked, unless the save may overwrite whatever is there.
    known: Option<Known>,
    /// The server the file is written on, for a file of a remote workspace's copy.
    store: Option<Arc<dyn Store>>,
    /// The file becomes the document's own, as of a "save as".
    adopts: bool,
}

impl std::fmt::Debug for SaveJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveJob")
            .field("path", &self.path)
            .field("revision", &self.revision)
            .field("known", &self.known)
            .field("store", &self.store.is_some())
            .finish_non_exhaustive()
    }
}

impl SaveJob {
    /// The server the job writes the file on, whose lane it runs on; `None` for a file of this Mac.
    pub fn store(&self) -> Option<Arc<dyn Store>> {
        self.store.clone()
    }

    /// Writes the file: in place of the old one, through symbolic links, with the old one's permissions, here or on
    /// the server. Refuses with `ChangedOnDisk` if another program changed the file since the document last looked.
    pub fn run(self) -> Result<Saved, SaveError> {
        self.run_pausing(&|_| Ok(()))
    }

    fn run_pausing(self, pause: Pause<'_>) -> Result<Saved, SaveError> {
        let bytes =
            disk::encode_as(self.format, self.charset, &self.text.to_string()).map_err(SaveError::Unmappable)?;
        let stamp = match &self.store {
            Some(store) => {
                store.write(&self.path, &bytes, self.known.and_then(|known| known.checksum))?;
                Stamp::of(&self.path)
            }
            None => {
                let known = self.known.as_ref().map(|known| &known.file);
                disk::write_with(&self.path, &bytes, known, pause)?
            }
        };
        Ok(Saved {
            copy: self.store.is_some(),
            path: self.path,
            text: self.text,
            format: self.format,
            charset: self.charset,
            revision: self.revision,
            stamp,
            fingerprint: Fingerprint::of(&bytes),
            checksum: Checksum::of(&bytes),
            adopts: self.adopts,
        })
    }

    /// `run` on the lane of its store and waited for, for a worker thread; `run` right here for a file of this Mac.
    pub fn run_queued(self) -> Result<Saved, SaveError> {
        match self.store.clone() {
            Some(store) => store::queued(&store, move |_| self.run()).map_err(SaveError::Io)?,
            None => self.run(),
        }
    }
}

/// A save that wrote its file, for `Document::end_save`.
#[derive(Debug, Clone)]
pub struct Saved {
    pub(crate) path: PathBuf,
    pub(crate) text: Text,
    pub(crate) format: FileFormat,
    pub(crate) charset: Option<Charset>,
    pub(crate) revision: Revision,
    stamp: Option<Stamp>,
    fingerprint: Fingerprint,
    checksum: Checksum,
    pub(crate) copy: bool,
    adopts: bool,
}

/// Puts `bytes` in the place of the file at `path` as a save does, if that still holds exactly `held` and may be
/// written: through symbolic links, with its permissions, and so that a crash leaves one of the two whole.
pub fn replace_bytes(path: &Path, held: &[u8], bytes: &[u8]) -> Result<(), SaveError> {
    if let Some(why) = disk::write_protection(path).map_err(SaveError::Io)? {
        return Err(SaveError::ReadOnly(why));
    }
    let known = Expected {
        stamp: None,
        fingerprint: Fingerprint::of(held),
        there: false,
    };
    disk::write_over(path, bytes, &known)?;
    Ok(())
}

impl Document {
    /// Starts a save to the document's file, doing as `changed` says if another program changed the file since the
    /// document last read or wrote it; `store` writes it on the server, which a file of a remote workspace's copy needs.
    pub fn begin_save(&self, changed: ChangedOnDisk, store: Option<Arc<dyn Store>>) -> Result<SaveJob, SaveError> {
        if let Some(why) = self.read_only {
            return Err(SaveError::ReadOnly(why));
        }
        if self.copy && store.is_none() {
            return Err(SaveError::ReadOnly(ReadOnly::Copy));
        }
        let path = self.path.clone().ok_or(SaveError::NoPath)?;
        let known = self
            .disk
            .as_ref()
            .filter(|_| changed != ChangedOnDisk::Overwrite)
            .map(|disk| Known {
                file: Expected {
                    stamp: disk.stamp,
                    fingerprint: disk.fingerprint,
                    there: changed == ChangedOnDisk::RefuseGone,
                },
                checksum: (!disk.removed).then_some(disk.checksum),
            });
        Ok(self.job(path, known, store, false))
    }

    /// Starts a save to `path`, which becomes the document's file once the save ends; whatever is there is replaced,
    /// on the server through `store` where `path` is in a remote workspace's copy.
    pub fn begin_save_as(&self, path: PathBuf, store: Option<Arc<dyn Store>>) -> Result<SaveJob, SaveError> {
        match self.read_only {
            Some(why) if why.is_lossy() => Err(SaveError::ReadOnly(why)),
            _ => Ok(self.job(path, None, store, true)),
        }
    }

    fn job(&self, path: PathBuf, known: Option<Known>, store: Option<Arc<dyn Store>>, adopts: bool) -> SaveJob {
        SaveJob {
            path,
            text: self.text.clone(),
            format: self.format,
            charset: self.charset,
            revision: self.revision,
            known,
            store,
            adopts,
        }
    }

    /// Takes note of a save that wrote its file; edits made while it wrote stay unsaved. A save of an older revision
    /// than the one known to be in the file, which finished after a newer save took note, changes nothing, and
    /// neither does a save to the document's own file once that has another path; whether the save was taken.
    pub fn end_save(&mut self, saved: Saved) -> bool {
        let newer = self.disk.as_ref().and_then(|disk| disk.revision);
        if self.path.as_ref() == Some(&saved.path) && newer.is_some_and(|newer| newer > saved.revision) {
            return false;
        }
        if !saved.adopts && self.path.as_ref() != Some(&saved.path) {
            return false;
        }
        if saved.charset == self.charset && saved.format == self.format {
            self.reencoded = false;
        }
        if self.path.as_ref() != Some(&saved.path) {
            self.path = Some(saved.path);
            if self.read_only.is_some_and(ReadOnly::is_permission) {
                self.read_only = None;
            }
            self.redetect_language();
        }
        self.copy = saved.copy;
        self.disk = Some(OnDisk {
            base: saved.text,
            revision: Some(saved.revision),
            stamp: saved.stamp,
            fingerprint: saved.fingerprint,
            checksum: saved.checksum,
            removed: false,
            generation: fresh_generation(),
            agrees: agreeing(&self.text, saved.revision == self.revision),
        });
        self.refresh_dirty();
        true
    }

    /// The bytes the file held when the document last read or wrote it, for staging exactly what was checked; `None`
    /// when the document's encoding no longer gives exactly those bytes, as its checksum tells.
    pub fn written_bytes(&self) -> Option<Vec<u8>> {
        let disk = self.disk.as_ref().filter(|disk| !disk.removed)?;
        let bytes = disk::encode_as(self.format, self.charset, &disk.base.to_string()).ok()?;
        (Checksum::of(&bytes) == disk.checksum).then_some(bytes)
    }

    /// Saves to the document's file and waits for it, through `store` for a file of a remote workspace's copy; see
    /// `begin_save`. For a worker thread when there is a store.
    pub fn save_through(&mut self, store: Option<Arc<dyn Store>>) -> Result<(), SaveError> {
        let saved = self.begin_save(ChangedOnDisk::Refuse, store)?.run_queued()?;
        self.end_save(saved);
        Ok(())
    }

    /// Saves to the document's file on this Mac and waits for it; see `begin_save`.
    pub fn save(&mut self) -> Result<(), SaveError> {
        self.save_through(None)
    }

    /// Saves to `path`, which becomes the document's file, and waits for it.
    #[cfg(test)]
    pub(crate) fn save_as(&mut self, path: PathBuf) -> Result<(), SaveError> {
        let saved = self.begin_save_as(path, None)?.run()?;
        self.end_save(saved);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
