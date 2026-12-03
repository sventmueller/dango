//! Where a document's file is written when this Mac holds only a copy of it, the server of a remote workspace (E211):
//! the checksum that tells the server whether its file is still the one the document read, and what the server does
//! with a file.

use std::fmt;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::channel;

use ide_core::lane::Lane;
use sha2::{Digest, Sha256};

/// The SHA-256 of a file's bytes; splat's `Fingerprint` is too weak to stand for the content on a server (E211).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Checksum([u8; 32]);

impl Checksum {
    /// The checksum of `bytes`.
    pub fn of(bytes: &[u8]) -> Checksum {
        Checksum(Sha256::digest(bytes).into())
    }

    /// In lowercase hexadecimal, as `sha256sum` prints it.
    pub fn hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl fmt::Debug for Checksum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Checksum({})", self.hex())
    }
}

/// What a store makes new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum New<'a> {
    /// An empty folder.
    Folder,
    /// A file holding these bytes.
    File(&'a [u8]),
}

/// Why a store did not write a file.
#[derive(Debug)]
pub enum StoreError {
    /// The file there no longer holds what the document read.
    Changed,
    /// The way there failed, or the server refused.
    Io(io::Error),
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> StoreError {
        StoreError::Io(error)
    }
}

/// The files of a copy as they are written: on the server, after which the copy follows. Every method blocks until the
/// server answered or the job's deadline passed; they run on [`Store::lane`], never on the main thread.
pub trait Store: Send + Sync {
    /// The queue of the copy's workspace, which runs its jobs one after the other.
    fn lane(&self) -> &Lane;
    /// Writes `bytes` as the file whose copy is `path`, if the file there still holds the bytes `expected` is the
    /// checksum of, and whatever it holds for `None`; a file there that already holds `bytes` counts as written. Where
    /// the file there holds something else, the copy holds that afterwards, for the conflict bar.
    fn write(&self, path: &Path, bytes: &[u8], expected: Option<Checksum>) -> Result<(), StoreError>;
    /// Makes `new` at `path` of the copy there; an error where something has that name already.
    fn create(&self, path: &Path, new: New<'_>) -> io::Result<()>;
    /// Gives `from` of the copy the name `to` there; an error where something else has that name already.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Deletes `path` of the copy there, a folder with everything in it; there is no Trash there.
    fn delete(&self, path: &Path) -> io::Result<()>;
    /// Whether the copy holds a file at `path`, from memory, so that the main thread may ask without the disk.
    fn holds(&self, path: &Path) -> bool;
}

/// Runs `work` with `store` on its lane and waits for the answer, for a worker thread that is not the lane's own; an
/// error where the lane takes no more jobs or the work panicked.
pub fn queued<T: Send + 'static>(
    store: &Arc<dyn Store>,
    work: impl FnOnce(&dyn Store) -> T + Send + 'static,
) -> io::Result<T> {
    ide_core::main_guard::blocking("waiting for a remote workspace's queue");
    let (answer, answered) = channel();
    let theirs = Arc::clone(store);
    store
        .lane()
        .ask(move || work(&*theirs), move |result| drop(answer.send(result)))
        .map_err(|_| refused())?;
    answered.recv().ok().flatten().ok_or_else(refused)
}

/// The error of a job the lane of a store did not run to its end.
pub fn refused() -> io::Error {
    io::Error::new(
        io::ErrorKind::Interrupted,
        "the remote workspace's queue did not run the job",
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use ide_core::LockIgnoringPoison;

    use super::*;

    /// A server of the tests: a map of files, and whether it answers.
    pub(crate) struct Fake {
        lane: Lane,
        pub(crate) files: Mutex<std::collections::BTreeMap<PathBuf, Vec<u8>>>,
        pub(crate) offline: Mutex<bool>,
    }

    impl Fake {
        pub(crate) fn new() -> Arc<Fake> {
            Arc::new(Fake {
                lane: Lane::new("fake store", 1, 8),
                files: Mutex::new(std::collections::BTreeMap::new()),
                offline: Mutex::new(false),
            })
        }
    }

    impl Store for Fake {
        fn lane(&self) -> &Lane {
            &self.lane
        }

        fn write(&self, path: &Path, bytes: &[u8], expected: Option<Checksum>) -> Result<(), StoreError> {
            if *self.offline.lock_ignoring_poison() {
                return Err(StoreError::Io(io::Error::from(io::ErrorKind::NotConnected)));
            }
            let mut files = self.files.lock_ignoring_poison();
            let now = files.get(path).map(|held| Checksum::of(held));
            if now == Some(Checksum::of(bytes)) {
                return Ok(());
            }
            if expected.is_some() && now != expected {
                return Err(StoreError::Changed);
            }
            files.insert(path.to_path_buf(), bytes.to_vec());
            Ok(())
        }

        fn create(&self, path: &Path, new: New<'_>) -> io::Result<()> {
            let mut files = self.files.lock_ignoring_poison();
            if files.contains_key(path) {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            files.insert(
                path.to_path_buf(),
                if let New::File(bytes) = new {
                    bytes.to_vec()
                } else {
                    Vec::new()
                },
            );
            Ok(())
        }

        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            let mut files = self.files.lock_ignoring_poison();
            let held = files.remove(from).ok_or(io::ErrorKind::NotFound)?;
            files.insert(to.to_path_buf(), held);
            Ok(())
        }

        fn delete(&self, path: &Path) -> io::Result<()> {
            self.files.lock_ignoring_poison().remove(path);
            Ok(())
        }

        fn holds(&self, path: &Path) -> bool {
            self.files.lock_ignoring_poison().contains_key(path)
        }
    }

    #[test]
    fn the_checksum_is_sha256_in_hex() {
        assert_eq!(
            Checksum::of(b"abc").hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_queued_job_runs_on_the_lane_and_answers() {
        let fake = Fake::new();
        let store: Arc<dyn Store> = fake.clone();
        let made = queued(&store, |store| store.create(Path::new("/c/a"), New::File(b"x")));
        assert!(matches!(made, Ok(Ok(()))));
        assert_eq!(fake.files.lock_ignoring_poison()[Path::new("/c/a")], b"x");
        let again = queued(&store, |store| store.create(Path::new("/c/a"), New::Folder)).unwrap();
        assert_eq!(again.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    }
}
