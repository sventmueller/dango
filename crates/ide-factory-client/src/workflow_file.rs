//! The project's workflow file as the app edits it: read when the dialog opens, and saved off the main thread on the
//! lane of its store, for a remote workspace that of its machine (E207), only over what it held then.

use std::io;
use std::path::Path;
use std::sync::Arc;

use ide_core::atomic_write;
use ide_core::explain::Explained;
use ide_document::{Checksum, New, Store, StoreError};
use ide_factory::workflow::WORKFLOW_FILE;
use ide_leitstand::MainThread;

use crate::{Then, lane};

/// The workflow file as it was read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Opened {
    text: Option<String>,
    /// What the file held; `None` where there was none or it could not be read.
    held: Option<Checksum>,
    /// Why the file that is there could not be read, which saving then leaves as it is.
    unread: Option<Explained>,
}

impl Opened {
    pub fn read(root: &Path) -> Opened {
        match std::fs::read_to_string(root.join(WORKFLOW_FILE)) {
            Ok(text) => Opened {
                held: Some(Checksum::of(text.as_bytes())),
                text: Some(text),
                unread: None,
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Opened::default(),
            Err(error) => Opened {
                unread: Some(Explained::of(&error)),
                ..Opened::default()
            },
        }
    }

    /// Why the file that is there could not be read.
    pub fn unread(&self) -> Option<&Explained> {
        self.unread.as_ref()
    }

    /// The file's text; `None` where the project has none or it could not be read.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
}

/// What saving does with a file that no longer holds what was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnChange {
    /// Leaves it and says so.
    Refuse,
    Overwrite,
}

/// Why the workflow file was not saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsaved {
    /// It no longer holds what was read, and is as it was; a copy of a remote workspace holds the new content now.
    Changed,
    Failed(Explained),
}

/// Writes `text` as the workflow file of the project at `root`, which read as `opened`, through `store` where the
/// folder is the copy of a remote workspace; `then` hears on the main thread how it went.
pub fn save(
    root: &Path,
    store: Option<Arc<dyn Store>>,
    (opened, text): (Opened, String),
    on_change: OnChange,
    mtm: MainThread,
    then: Then<Result<(), Unsaved>>,
) {
    let path = root.join(WORKFLOW_FILE);
    let theirs = store.clone();
    let work = move || match (opened.unread(), theirs) {
        (Some(why), _) => Err(Unsaved::Failed(why.clone())),
        (None, Some(store)) => write_there(&*store, &path, text.as_bytes(), &opened, on_change),
        (None, None) => write_here(&path, text.as_bytes(), &opened, on_change),
    };
    lane::run(store.as_ref(), work, not_run, mtm, then);
}

/// The lane took no more work, or the work panicked.
fn not_run() -> Result<(), Unsaved> {
    Err(failed(&io::ErrorKind::Interrupted.into()))
}

fn failed(error: &io::Error) -> Unsaved {
    Unsaved::Failed(Explained::of(error))
}

fn write_here(path: &Path, bytes: &[u8], opened: &Opened, on_change: OnChange) -> Result<(), Unsaved> {
    let now = match std::fs::read(path) {
        Ok(held) => Some(held),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(failed(&error)),
    };
    if now.as_deref() == Some(bytes) {
        return Ok(());
    }
    if on_change == OnChange::Refuse && now.as_deref().map(Checksum::of) != opened.held {
        return Err(Unsaved::Changed);
    }
    let written = match (now, on_change) {
        // The file a link leads to is written, not the link.
        (Some(_), _) => path
            .canonicalize()
            .and_then(|path| atomic_write::write_keeping_permissions(&path, bytes)),
        (None, OnChange::Overwrite) => atomic_write::write(path, bytes),
        (None, OnChange::Refuse) => {
            let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
            folder.and_then(|()| atomic_write::create(path, bytes))
        }
    };
    written.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => Unsaved::Changed,
        _ => failed(&error),
    })
}

fn write_there(
    store: &dyn Store,
    path: &Path,
    bytes: &[u8],
    opened: &Opened,
    on_change: OnChange,
) -> Result<(), Unsaved> {
    let write = |expected| {
        store.write(path, bytes, expected).map_err(|error| match error {
            StoreError::Changed => Unsaved::Changed,
            StoreError::Io(error) => failed(&error),
        })
    };
    if let (OnChange::Refuse, Some(held)) = (on_change, opened.held) {
        return write(Some(held));
    }
    if let Some(folder) = path.parent() {
        match store.create(folder, New::Folder) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(failed(&error)),
            _ => {}
        }
    }
    if on_change == OnChange::Overwrite {
        return write(None);
    }
    match store.create(path, New::File(bytes)) {
        Ok(()) => Ok(()),
        // Expecting an empty file has the store bring the content there into the copy, for reading it again.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => write(Some(Checksum::of(b""))),
        Err(error) => Err(failed(&error)),
    }
}

#[cfg(test)]
mod tests;
