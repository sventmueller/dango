//! The files the server keeps what it took in (E416, E424): read so that a file that could not be read is never taken
//! for an empty one, written at once where a call may only run once it is on the disk, and otherwise written soon on a
//! thread of its own, the newest state only, so the agents' thread does not wait for the disk (C25, F20).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use ide_core::LockRepairing;
use serde::de::DeserializeOwned;

/// What reading a kept file found.
#[derive(Debug)]
pub(crate) enum Read<T> {
    /// There is no file yet, or a power loss left it empty.
    Missing,
    Held(T),
    /// It holds something else, a copy of which was kept beside it; what it held is lost.
    Damaged,
    /// It could not be read now, so what it holds is unknown and it must not be written over.
    Unreadable,
}

/// Reads the kept file `file`.
pub(crate) fn read<T: DeserializeOwned>(file: &Path) -> Read<T> {
    match ide_core::atomic_write::read_json(file) {
        Ok(None) => Read::Missing,
        Ok(Some(value)) => Read::Held(value),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            ide_core::diag::report("server", format!("a kept file was damaged: {error}"));
            Read::Damaged
        }
        Err(error) => {
            ide_core::diag::report("server", format!("a kept file could not be read: {error}"));
            Read::Unreadable
        }
    }
}

/// What loading the calls a kept file holds found.
#[derive(Debug)]
pub(crate) enum Loaded<T> {
    Known {
        held: Option<T>,
        /// When the file was last found damaged, in milliseconds since 1970: a call from before it that the file does
        /// not hold may have run (E476).
        unsure: Option<f64>,
    },
    /// What it holds, or since when it may lack calls, could not be read or noted now: it must not be written over.
    Unreadable,
}

/// Loads the calls kept in `file` at `now`, each remembered for `lifetime`, both in milliseconds. A damaged file is set
/// aside, and the time of it is on the disk before this returns, so a later run of the server still knows it.
pub(crate) fn load<T: DeserializeOwned>(file: &Path, now: f64, lifetime: f64) -> Loaded<T> {
    let note = unsure_note(file);
    let held = match read::<T>(file) {
        Read::Held(held) => Some(held),
        Read::Missing if !file.exists() => None,
        Read::Missing | Read::Damaged => {
            if let Err(error) = ide_core::atomic_write::write_json(&note, &now) {
                ide_core::diag::report("server", format!("the damage of a kept file was not noted: {error}"));
                return Loaded::Unreadable;
            }
            return Loaded::Known {
                held: None,
                unsure: Some(now),
            };
        }
        Read::Unreadable => return Loaded::Unreadable,
    };
    let unsure = match read::<f64>(&note) {
        Read::Held(at) => Some(at),
        Read::Missing if !note.exists() => None,
        Read::Missing | Read::Damaged => Some(now),
        Read::Unreadable => return Loaded::Unreadable,
    };
    Loaded::Known {
        held,
        unsure: unsure.filter(|at| now - at <= lifetime),
    }
}

/// The file beside `file` that keeps when it was found damaged.
pub(crate) fn unsure_note(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".unsure");
    file.with_file_name(name)
}

#[derive(Default)]
struct State {
    file: Option<PathBuf>,
    /// The newest state that waits for the writing thread, with its number.
    pending: Option<(u64, Vec<u8>)>,
    /// The number of the newest state on the disk.
    written: u64,
    writing: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Held while a state goes to the disk, so two writes never cross and an older one never lands last.
    disk: Mutex<()>,
    idle: Condvar,
}

/// The writer of one kept file; each state handed to it carries a number that rises with every change, so only the
/// newest is written.
#[derive(Default)]
pub(crate) struct Journal {
    shared: Arc<Shared>,
}

impl Journal {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.shared.state.lock_repairing("a kept file's writer", |_| {})
    }

    /// Writes to `file` from now on.
    pub(crate) fn keep_in(&self, file: PathBuf) {
        self.lock().file = Some(file);
    }

    /// Writes state `number`, `bytes`, before it returns; without a file there is nothing to write.
    pub(crate) fn write_now(&self, number: u64, bytes: &[u8]) -> io::Result<()> {
        write(&self.shared, number, bytes)
    }

    /// Lets state `number`, `bytes`, be written soon on the writer's thread.
    pub(crate) fn write_soon(&self, number: u64, bytes: Vec<u8>) {
        let mut state = self.lock();
        if state.file.is_none() || state.written >= number {
            return;
        }
        if state.pending.as_ref().is_some_and(|(pending, _)| *pending >= number) {
            return;
        }
        state.pending = Some((number, bytes));
        if state.writing {
            return;
        }
        state.writing = true;
        drop(state);
        let shared = Arc::clone(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("server-journal".into())
            .spawn(move || drain(&shared));
        if let Err(error) = spawned {
            ide_core::diag::report("server", format!("no thread to keep a file: {error}"));
            drain(&self.shared);
        }
    }

    /// Writes what waits before it returns, as the server does before it ends.
    pub(crate) fn flush(&self) {
        let pending = self.lock().pending.take();
        if let Some((number, bytes)) = pending
            && let Err(error) = write(&self.shared, number, &bytes)
        {
            ide_core::diag::report("server", format!("a kept file was not written: {error}"));
        }
        let mut state = self.lock();
        while state.writing {
            state = match self.shared.idle.wait(state) {
                Ok(state) => state,
                Err(poisoned) => poisoned.into_inner(),
            };
        }
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Writes what waits until nothing does.
fn drain(shared: &Shared) {
    loop {
        let mut state = shared.state.lock_repairing("a kept file's writer", |_| {});
        let Some((number, bytes)) = state.pending.take() else {
            state.writing = false;
            drop(state);
            shared.idle.notify_all();
            return;
        };
        drop(state);
        if let Err(error) = write(shared, number, &bytes) {
            ide_core::diag::report("server", format!("a kept file was not written: {error}"));
        }
    }
}

fn write(shared: &Shared, number: u64, bytes: &[u8]) -> io::Result<()> {
    let _disk = shared.disk.lock_repairing("a kept file's disk", |_| {});
    let file = {
        let state = shared.state.lock_repairing("a kept file's writer", |_| {});
        if state.written >= number {
            return Ok(());
        }
        state.file.clone()
    };
    let Some(file) = file else {
        return Ok(());
    };
    ide_core::atomic_write::write(&file, bytes)?;
    let mut state = shared.state.lock_repairing("a kept file's writer", |_| {});
    state.written = state.written.max(number);
    if state.pending.as_ref().is_some_and(|(pending, _)| *pending <= number) {
        state.pending = None;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_state_lands_and_a_damaged_or_unreadable_file_is_told_apart() {
        let scratch = ide_core::testing::Scratch::new("server-journal");
        let file = scratch.path().join("kept.json");
        assert!(matches!(read::<Vec<u8>>(&file), Read::Missing));
        let journal = Journal::default();
        journal.keep_in(file.clone());
        journal.write_now(2, b"[2]").unwrap();
        journal.write_soon(1, b"[1]".to_vec());
        journal.flush();
        assert!(
            matches!(read::<Vec<u8>>(&file), Read::Held(kept) if kept == [2]),
            "an older state never lands"
        );
        journal.write_soon(3, b"[3]".to_vec());
        journal.flush();
        assert!(matches!(read::<Vec<u8>>(&file), Read::Held(kept) if kept == [3]));

        std::fs::write(&file, b"{damaged").unwrap();
        assert!(matches!(read::<Vec<u8>>(&file), Read::Damaged));
        let folder = scratch.path().join("a-folder.json");
        std::fs::create_dir(&folder).unwrap();
        assert!(matches!(read::<Vec<u8>>(&folder), Read::Unreadable));
    }

    #[test]
    fn the_time_of_a_damage_outlives_the_file_written_over_it_until_its_calls_expired() {
        let scratch = ide_core::testing::Scratch::new("server-journal-unsure");
        let file = scratch.path().join("kept.json");
        let found = |now: f64| match load::<Vec<u8>>(&file, now, 100.0) {
            Loaded::Known { held, unsure } => Some((held, unsure)),
            Loaded::Unreadable => None,
        };
        assert_eq!(found(5.0), Some((None, None)), "no file yet");
        std::fs::write(&file, b"{damaged").unwrap();
        assert_eq!(found(10.0), Some((None, Some(10.0))));
        std::fs::write(&file, b"[1]").unwrap();
        assert_eq!(found(20.0), Some((Some(vec![1]), Some(10.0))), "a later run knows it");
        assert_eq!(found(111.0), Some((Some(vec![1]), None)), "no call from then can come");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(found(120.0), Some((None, Some(120.0))), "a torn file lost its calls");

        std::fs::remove_file(unsure_note(&file)).unwrap();
        std::fs::create_dir(unsure_note(&file)).unwrap();
        assert_eq!(found(130.0), None, "a damage that cannot be noted is not written over");
        assert!(std::fs::read(&file).unwrap().is_empty());
    }
}
