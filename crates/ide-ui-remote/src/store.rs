//! How the documents and the file list write a remote workspace's copy (E211): on the server, through the workspace's
//! copy, one job after the other on the workspace's own queue, never on the main thread.

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_document::{Checksum, New, Store, StoreError};
use ide_mirror::{Mirror, WriteError};
use splat_i18n::t;

/// How many changes may wait for the server.
const WAITING: usize = 64;

/// The store of one remote workspace: whatever copy the workspace has now, also after it was pointed elsewhere.
pub(crate) struct Writes {
    mirror: Arc<Mutex<Mirror>>,
    lane: Lane,
}

impl Writes {
    pub(crate) fn new(mirror: Arc<Mutex<Mirror>>) -> Writes {
        Writes {
            mirror,
            lane: Lane::new("remote-changes", 1, WAITING),
        }
    }

    fn mirror(&self) -> Mirror {
        self.mirror.lock_ignoring_poison().clone()
    }
}

impl Store for Writes {
    fn lane(&self) -> &Lane {
        &self.lane
    }

    fn write(&self, path: &Path, bytes: &[u8], expected: Option<Checksum>) -> Result<(), StoreError> {
        let expected = expected.map(|checksum| checksum.hex());
        self.mirror()
            .write(path, bytes, expected.as_deref())
            .map_err(|error| match error {
                WriteError::Changed => StoreError::Changed,
                WriteError::Io(error) => StoreError::Io(said(error)),
            })
    }

    fn create(&self, path: &Path, new: New<'_>) -> io::Result<()> {
        let bytes = match new {
            New::Folder => None,
            New::File(bytes) => Some(bytes),
        };
        self.mirror().create(path, bytes).map_err(said)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.mirror().rename(from, to).map_err(said)
    }

    fn delete(&self, path: &Path) -> io::Result<()> {
        self.mirror().delete(path).map_err(said)
    }

    fn holds(&self, path: &Path) -> bool {
        self.mirror.lock_ignoring_poison().holds(path)
    }
}

/// Git on the server of whatever copy the workspace has now, also after it was pointed elsewhere, which refuses until
/// the user let the workspace run programs there; for the checkpoints an agent's session takes there.
pub(crate) struct CurrentGit(pub(crate) Arc<Mutex<Mirror>>);

impl CurrentGit {
    fn server(&self) -> Arc<dyn ide_git::Server> {
        self.0.lock_ignoring_poison().git_server()
    }
}

impl ide_git::Server for CurrentGit {
    fn there(&self, path: &Path) -> Option<std::path::PathBuf> {
        self.server().there(path)
    }

    fn here(&self, path: &Path) -> Option<std::path::PathBuf> {
        self.server().here(path)
    }

    fn run(&self, job: &ide_git::Job<'_>) -> io::Result<ide_git::Ran> {
        self.server().run(job)
    }

    fn changed(&self) {
        self.server().changed();
    }

    fn follow(&self) {
        self.server().follow();
    }
}

/// `error` in words that name the server where the system's own have none or would mean this Mac's volume.
fn said(error: io::Error) -> io::Error {
    let words = match error.kind() {
        io::ErrorKind::NotConnected => t("Keine Verbindung zum Server; die Änderungen bleiben hier ungesichert."),
        io::ErrorKind::StorageFull => {
            t("Auf dem Server ist kein Speicherplatz mehr frei; die Änderungen bleiben hier ungesichert.")
        }
        _ => return error,
    };
    io::Error::new(error.kind(), Explained(words.to_string()))
}

#[cfg(test)]
mod tests;
