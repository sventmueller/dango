//! The calls a server took under ids of their own, each of which runs once at most, also over a restart (E416, E424):
//! what [`Calls`] of a Mac client and commands of the iPhone share. A call runs only once its id is on the disk (C6),
//! where it costs a line of the file's log ([`crate::journal`]); the whole table is written on a thread of its own once
//! the log outgrew it, and when the server ends, so that an older version reads it too. An id is kept its whole
//! lifetime, and while the table is full a new call is refused rather than an id forgotten early (C24, F12).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use ide_core::{LockRepairing, atomic_write};

use crate::journal::{self, Loaded, Record};

/// How large a log grows before the whole table is written, unless the table is larger still.
const LOG_BYTES: usize = 1 << 20;

/// How many calls a table remembers, and how many bytes of them.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    pub calls: usize,
    pub bytes: usize,
}

/// A call as a table remembers it.
pub trait Entry: Sized + Send + 'static {
    /// As it stands in the file.
    type Kept: Record;

    /// What a table of them holds, for the diagnostics.
    const WHAT: &'static str;
    /// How long after [`Entry::at`] it is remembered, in milliseconds.
    const LIFETIME_MS: f64;
    /// How long a damage of the file matters, in milliseconds.
    const UNSURE_MS: f64;
    const ROOM: Room;
    /// What calls that stop or answer something find beyond [`Entry::ROOM`], so a table full of others does not hold
    /// them up.
    const RESERVED: Room;

    /// When it came, in milliseconds since 1970.
    fn at(&self) -> f64;
    /// How many bytes of the table's room it takes.
    fn weight(&self) -> usize;
    /// What the file keeps of it as the call `key`, if anything.
    fn kept(&self, key: &str) -> Option<Self::Kept>;
    /// What `kept` is once the server that took it ended; `None` for a call that may run again.
    fn after_restart(kept: Self::Kept) -> Option<Self>;
}

/// The calls by their ids. What changes in `taken` reaches the disk by [`Calls::change`] and [`Calls::take`].
pub struct Table<E> {
    pub taken: HashMap<String, E>,
    /// The file could not be read, so what it holds is unknown and it is not written over (C25).
    blind: Option<PathBuf>,
    /// When the file was found damaged: a call from before it that the table does not know may have run (E476).
    unsure: Option<f64>,
}

impl<E: Entry> Table<E> {
    /// Whether what the file holds is not known.
    pub fn is_blind(&self) -> bool {
        self.blind.is_some()
    }

    /// When the file was found damaged, as long as a call from before it may still come at `now`.
    pub fn unsure(&self, now: f64) -> Option<f64> {
        self.unsure.filter(|at| now - at <= E::UNSURE_MS)
    }

    /// Forgets the calls whose lifetime ended before `now`.
    pub fn expire(&mut self, now: f64) {
        self.taken.retain(|_, entry| now - entry.at() <= E::LIFETIME_MS);
    }

    /// Whether `entry` finds room, one of an `urgent` call also in what is kept for those.
    pub fn has_room(&self, entry: &E, urgent: bool) -> bool {
        let bytes: usize = self.taken.values().map(Entry::weight).sum();
        let (calls, most) = match urgent {
            true => (E::ROOM.calls + E::RESERVED.calls, E::ROOM.bytes + E::RESERVED.bytes),
            false => (E::ROOM.calls, E::ROOM.bytes),
        };
        self.taken.len() < calls && bytes + entry.weight() <= most
    }

    /// Takes in what `file` holds at `now` beside what is there already; whether that is known now.
    fn read(&mut self, file: &Path, now: f64) -> bool {
        let Loaded::Known { held, unsure } = journal::load::<E::Kept>(file, now, E::UNSURE_MS) else {
            self.blind = Some(file.to_owned());
            return false;
        };
        for kept in held {
            let key = kept.key().to_owned();
            if let Some(entry) = E::after_restart(kept).filter(|entry| now - entry.at() <= E::LIFETIME_MS) {
                self.taken.entry(key).or_insert(entry);
            }
        }
        self.unsure = unsure;
        self.blind = None;
        true
    }
}

/// What waits for the disk.
#[derive(Default)]
struct Waiting {
    file: Option<PathBuf>,
    /// Lines for the log, in the order of their changes.
    lines: Vec<u8>,
    /// The file and its log lack a change, so the whole table has to be written.
    stale: bool,
    /// The log outgrew the table.
    outgrown: bool,
    /// The writer's thread runs.
    writing: bool,
}

/// How large the files are.
#[derive(Default)]
struct Sizes {
    log: usize,
    table: usize,
}

/// Locks are taken in the order `whole`, `log`, `table`, `waiting`.
struct Shared<E> {
    table: Mutex<Table<E>>,
    waiting: Mutex<Waiting>,
    /// Held while something goes to the log, so its lines stand in the order of the changes.
    log: Mutex<Sizes>,
    /// Held while the whole table is written, so an older state never lands last.
    whole: Mutex<()>,
}

/// The calls a server took, kept in a file.
pub struct Calls<E: Entry> {
    shared: Arc<Shared<E>>,
}

impl<E: Entry> Default for Calls<E> {
    fn default() -> Calls<E> {
        let table = Table {
            taken: HashMap::new(),
            blind: None,
            unsure: None,
        };
        Calls {
            shared: Arc::new(Shared {
                table: Mutex::new(table),
                waiting: Mutex::default(),
                log: Mutex::default(),
                whole: Mutex::default(),
            }),
        }
    }
}

impl<E: Entry> Calls<E> {
    pub fn lock(&self) -> MutexGuard<'_, Table<E>> {
        self.shared.table()
    }

    /// Keeps the calls in `file` from now on, taking in those it holds whose lifetime did not end at `now`.
    pub fn keep_in(&self, file: PathBuf, now: f64) {
        let mut table = self.lock();
        let known = table.read(&file, now);
        self.shared.waiting().file = Some(file);
        drop(table);
        if known && let Err(error) = self.shared.write_whole() {
            report::<E>(&error);
        }
    }

    /// Reads the file again where it could not be read before; whether what it holds is known now.
    pub fn is_known(&self, table: &mut Table<E>, now: f64) -> bool {
        let Some(file) = table.blind.clone() else { return true };
        let known = table.read(&file, now);
        if known {
            self.shared.waiting().stale = true;
        }
        known
    }

    /// Takes the call `key` as `entry`, which is on the disk before this returns; an error where it could not be put
    /// there, which an `urgent` call does without and any other is not taken for.
    pub fn take(&self, mut table: MutexGuard<'_, Table<E>>, key: &str, entry: E, urgent: bool) -> io::Result<()> {
        table.taken.insert(key.to_owned(), entry);
        if table.is_blind() {
            return Ok(());
        }
        let Err(error) = self.change_now(table, key) else {
            return Ok(());
        };
        if urgent {
            return Ok(());
        }
        let mut table = self.lock();
        table.taken.remove(key);
        // Another change may have written the table meanwhile, with the call in it.
        self.shared.waiting().stale = true;
        Err(error)
    }

    /// Keeps what became of the call `key` in the table, or that it is no longer there, on the disk before this returns.
    pub fn change_now(&self, table: MutexGuard<'_, Table<E>>, key: &str) -> io::Result<()> {
        if table.is_blind() || self.shared.waiting().file.is_none() {
            return Ok(());
        }
        let line = journal::line(key, table.taken.get(key).and_then(|entry| entry.kept(key)))?;
        drop(table);
        self.shared.write_now(&line)?;
        self.write_soon();
        Ok(())
    }

    /// Keeps what became of the call `key` as [`Calls::change_now`] does, soon and on a thread of its own.
    pub fn change(&self, table: MutexGuard<'_, Table<E>>, key: &str) {
        if table.is_blind() || self.shared.waiting().file.is_none() {
            return;
        }
        match journal::line(key, table.taken.get(key).and_then(|entry| entry.kept(key))) {
            Ok(line) => self.shared.waiting().lines.extend(line),
            Err(error) => return report::<E>(&error.into()),
        }
        drop(table);
        self.write_soon();
    }

    /// Has the writer's thread write what waits, if anything does.
    fn write_soon(&self) {
        let mut waiting = self.shared.waiting();
        if waiting.writing || !waiting.is_due() {
            return;
        }
        waiting.writing = true;
        drop(waiting);
        let shared = Arc::clone(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("server-journal".into())
            .spawn(move || shared.write_waiting());
        if let Err(error) = spawned {
            ide_core::diag::report("server", format!("no thread to keep a file: {error}"));
            self.shared.write_waiting();
        }
    }

    /// Writes what waits and takes the log into the file, as the server does before it ends.
    pub fn flush(&self) {
        if let Err(error) = self.shared.fold() {
            report::<E>(&error);
        }
    }
}

impl<E: Entry> Drop for Calls<E> {
    fn drop(&mut self) {
        self.flush();
    }
}

fn report<E: Entry>(error: &io::Error) {
    ide_core::diag::report("server", format!("{} were not kept: {error}", E::WHAT));
}

impl Waiting {
    fn is_due(&self) -> bool {
        self.stale || self.outgrown || !self.lines.is_empty()
    }
}

impl<E: Entry> Shared<E> {
    /// Every change of a table is a single operation on its map, so a panic leaves none half done to repair.
    fn table(&self) -> MutexGuard<'_, Table<E>> {
        self.table.lock_repairing(E::WHAT, |_| {})
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock_repairing("what waits to be kept", |_| {})
    }

    fn log(&self) -> MutexGuard<'_, Sizes> {
        self.log.lock_repairing("the log of a kept file", |_| {})
    }

    fn whole(&self) -> MutexGuard<'_, ()> {
        self.whole.lock_repairing("a kept file", |_| {})
    }

    /// Adds `line`, whose change is in the table, to the log behind those that wait.
    fn write_now(&self, line: &[u8]) -> io::Result<()> {
        let mut log = self.log();
        if self.waiting().stale {
            drop(log);
            return self.write_whole();
        }
        self.append(&mut log, line)
    }

    /// Adds the lines that wait and `line` to the log.
    fn append(&self, log: &mut Sizes, line: &[u8]) -> io::Result<()> {
        let mut waiting = self.waiting();
        let mut lines = std::mem::take(&mut waiting.lines);
        lines.extend_from_slice(line);
        let Some(file) = waiting.file.clone().filter(|_| !lines.is_empty()) else {
            return Ok(());
        };
        drop(waiting);
        let [_, path] = journal::logs_of(&file);
        let written = atomic_write::append(&path, &lines);
        let mut waiting = self.waiting();
        match written {
            Ok(()) => {
                log.log += lines.len();
                waiting.outgrown = log.log > LOG_BYTES.max(log.table);
                Ok(())
            }
            // It may hold a part of the lines now, behind which nothing may follow.
            Err(error) => {
                waiting.stale = true;
                Err(error)
            }
        }
    }

    /// The whole table as its file holds it, `None` while that must not be written over.
    fn state(&self) -> Option<serde_json::Result<Vec<u8>>> {
        let kept: Vec<E::Kept> = {
            let table = self.table();
            if table.is_blind() {
                return None;
            }
            (table.taken.iter())
                .filter_map(|(key, entry)| entry.kept(key))
                .collect()
        };
        Some(serde_json::to_vec(&kept))
    }

    /// Writes the whole table in place of the file and its logs.
    fn write_whole(&self) -> io::Result<()> {
        let _whole = self.whole();
        let mut log = self.log();
        self.replace(&mut log)
    }

    fn replace(&self, log: &mut Sizes) -> io::Result<()> {
        let file = {
            let mut waiting = self.waiting();
            // Before the table is read, so what is added meanwhile stays.
            waiting.lines.clear();
            waiting.stale = true;
            waiting.file.clone()
        };
        let Some(file) = file else { return Ok(()) };
        let Some(state) = self.state() else { return Ok(()) };
        let written = state.map_err(io::Error::from).and_then(|state| {
            atomic_write::write(&file, &state)?;
            for path in journal::logs_of(&file) {
                atomic_write::remove(&path)?;
            }
            Ok(state.len())
        });
        let mut waiting = self.waiting();
        match written {
            Ok(length) => {
                *log = Sizes { log: 0, table: length };
                (waiting.stale, waiting.outgrown) = (false, false);
                Ok(())
            }
            Err(error) => {
                waiting.stale = true;
                Err(error)
            }
        }
    }

    /// Writes the whole table while calls go on being added to a new log.
    fn take_in_log(&self) -> io::Result<()> {
        let _whole = self.whole();
        let mut log = self.log();
        let Some(file) = self.waiting().file.clone() else {
            return Ok(());
        };
        let [old, path] = journal::logs_of(&file);
        // One that is still there was not taken in, and a second one has no place beside it.
        if old.exists() || !path.exists() {
            return self.replace(&mut log);
        }
        std::fs::rename(&path, &old)?;
        log.log = 0;
        self.waiting().outgrown = false;
        drop(log);
        let Some(state) = self.state() else { return Ok(()) };
        let written = state.map_err(io::Error::from).and_then(|state| {
            atomic_write::write(&file, &state)?;
            atomic_write::remove(&old)?;
            Ok(state.len())
        });
        match written {
            Ok(length) => {
                self.log().table = length;
                Ok(())
            }
            Err(error) => {
                self.waiting().stale = true;
                Err(error)
            }
        }
    }

    /// Writes the whole table where the file alone lacks something of it.
    fn fold(&self) -> io::Result<()> {
        let _whole = self.whole();
        let mut log = self.log();
        let is_due = {
            let waiting = self.waiting();
            let Some(file) = &waiting.file else { return Ok(()) };
            waiting.is_due() || journal::logs_of(file).iter().any(|log| log.exists())
        };
        if is_due { self.replace(&mut log) } else { Ok(()) }
    }

    /// Writes until nothing waits; what a disk refuses waits for the next change.
    fn write_waiting(&self) {
        loop {
            let (stale, outgrown) = {
                let is_blind = self.table().is_blind();
                let mut waiting = self.waiting();
                if is_blind || !waiting.is_due() {
                    waiting.writing = false;
                    return;
                }
                (waiting.stale, waiting.outgrown)
            };
            let written = match (stale, outgrown) {
                (true, _) => self.write_whole(),
                (false, true) => self.take_in_log(),
                (false, false) => self.append(&mut self.log(), &[]),
            };
            if let Err(error) = written {
                self.waiting().writing = false;
                report::<E>(&error);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests;
