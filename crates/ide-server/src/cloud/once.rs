//! Each command of the iPhone runs once on the server (E410), whether it comes the direct way, through iCloud or both:
//! the hub keeps the commands it took by their ids, with how each ended, as long as a command lives, and keeps them in
//! a file so a restart neither runs one again nor forgets one that was running (E416). A lasting command runs only once
//! its id is on the disk (C6); one that only reads is not kept at all (F23). The table is bounded by count and bytes,
//! past which a new command is refused as not run, never an id forgotten in its lifetime (C24); a file that cannot be
//! read is not written over, and lasting commands wait until it reads (C25).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use ide_companion::{Action, COMMAND_LIFETIME_MS, Detail};
use ide_core::LockRepairing;
use serde::{Deserialize, Serialize};

use super::carry::{self, Handled};
use crate::journal::{self, Journal};

/// How many commands the hub keeps at most.
pub(crate) const COMMANDS: usize = 4096;

/// How many bytes of answers the hub keeps at most.
pub(crate) const COMMAND_BYTES: usize = 16 << 20;

/// What commands that stop or answer an agent find beyond that, so a table full of others does not hold them up.
const RESERVED: usize = 512;
const RESERVED_BYTES: usize = 1 << 20;

/// The longest id taken; the iPhone's are a few dozen bytes.
const ID_BYTES: usize = 256;

/// How the hub takes a command, by what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    /// It only reads, so it may run again and is not kept.
    Read,
    /// It runs only once its id is on the disk.
    Lasting,
    /// It stops an agent or answers it, which nothing the hub lost or cannot keep holds up: carrying it out compares it
    /// with what runs or waits by then.
    Urgent,
}

impl Sort {
    pub(crate) fn of(action: &Action) -> Sort {
        match action {
            Action::Stop { .. } | Action::StopTask { .. } | Action::Answer { .. } => Sort::Urgent,
            action if lasting(action) => Sort::Lasting,
            _ => Sort::Read,
        }
    }
}

/// How far the sending time of a command may be off from the server's clock, in milliseconds: the iPhone corrects its
/// own by at most this much (`ide-companion-ios`, `clock.rs`), and one that measured nothing yet not at all.
pub(crate) const CLOCKS_MS: f64 = 5.0 * 60.0 * 1000.0;

/// What became of a command the hub took.
#[derive(Debug, Clone)]
enum Taken {
    Running,
    /// It ended so; `written` once its receipt is in iCloud.
    Ended {
        handled: Box<Handled>,
        written: bool,
    },
}

/// A command the hub took, with when it was sent.
#[derive(Debug, Clone)]
struct Entry {
    sent: f64,
    taken: Taken,
    /// For a prompt, what its session's user lines were like when it went, which tells after a restart whether one
    /// more arrived (E416).
    noted: Noted,
}

/// What a prompt's session's user lines were like when it went: how many showed its text as the iPhone sees it, and
/// how many had its print, its text and its images' bytes (C20).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Noted {
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "matching")]
    pub(crate) shown: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) print: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) printed: Option<usize>,
    /// Whether its prompt is noted on the disk before it goes, so an entry without a note proves none went (F8).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) promised: bool,
}

impl Noted {
    /// Whether the command's prompt provably never went to an agent.
    pub(crate) fn none_went(&self) -> bool {
        self.promised && self.shown.is_none() && self.print.is_none()
    }
}

/// What a command found when it came.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Begun {
    /// It is new and runs now; [`Once::end`] or [`Once::drop_it`] must follow.
    New,
    /// It still runs, having come the other way or before.
    Running,
    /// It ran already and ended so, with whether its receipt is in iCloud.
    Ended(Box<Handled>, bool),
    /// It was not taken and did not run, for this reason; it may come again under its id.
    Refused(String),
}

/// How a command ended as the file keeps it; one still running when it was written counts as unclear once read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Kept {
    Running,
    Done,
    Silent,
    Detail(Box<Detail>),
    Refused(String),
    Unclear(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeptEntry {
    id: String,
    sent: f64,
    outcome: Kept,
    #[serde(flatten)]
    noted: Noted,
}

impl KeptEntry {
    fn of(id: &str, entry: &Entry) -> Option<KeptEntry> {
        let outcome = match &entry.taken {
            Taken::Running => Kept::Running,
            Taken::Ended { handled, .. } => match &**handled {
                Handled::Done => Kept::Done,
                Handled::Silent => Kept::Silent,
                Handled::Detail(detail) | Handled::DetailAsset(detail, _) => Kept::Detail(Box::new(detail.clone())),
                Handled::Refused(why) => Kept::Refused(why.clone()),
                Handled::Unclear(why) => Kept::Unclear(why.clone()),
                Handled::Forward { .. } | Handled::NotRun(_) => return None,
            },
        };
        Some(KeptEntry {
            id: id.to_owned(),
            sent: entry.sent,
            outcome,
            noted: entry.noted.clone(),
        })
    }

    fn entry(self) -> (String, Entry) {
        let handled = match self.outcome {
            Kept::Running => carry::unknown(),
            Kept::Done => Handled::Done,
            Kept::Silent => Handled::Silent,
            Kept::Detail(detail) => Handled::Detail(*detail),
            Kept::Refused(why) => Handled::Refused(why),
            Kept::Unclear(why) => Handled::Unclear(why),
        };
        // Its receipt is written again, as whether the last one reached iCloud is not kept.
        let entry = Entry {
            sent: self.sent,
            noted: self.noted,
            taken: Taken::Ended {
                handled: Box::new(handled),
                written: false,
            },
        };
        (self.id, entry)
    }
}

#[derive(Default)]
struct Table {
    taken: HashMap<String, Entry>,
    /// Rises with every change, so the writer lands the newest state only.
    number: u64,
    /// The file that could not be read, while it cannot.
    blind: Option<PathBuf>,
    /// When the file was found damaged: a lasting command sent before it that the hub does not know may have run.
    damaged: Option<f64>,
}

impl Table {
    fn snapshot(&mut self) -> (u64, Vec<u8>) {
        self.number += 1;
        let kept: Vec<KeptEntry> = (self.taken.iter())
            .filter_map(|(id, entry)| KeptEntry::of(id, entry))
            .collect();
        (self.number, serde_json::to_vec(&kept).unwrap_or_default())
    }

    fn take_in(&mut self, kept: Vec<KeptEntry>, now: f64) {
        for kept in kept.into_iter().filter(|kept| now - kept.sent <= COMMAND_LIFETIME_MS) {
            let (id, entry) = kept.entry();
            self.taken.entry(id).or_insert(entry);
        }
    }

    /// Reads `file`, or again the one that could not be read; whether what it holds is known now.
    fn read(&mut self, file: &std::path::Path, now: f64) -> bool {
        match journal::load::<Vec<KeptEntry>>(file, now, COMMAND_LIFETIME_MS + CLOCKS_MS) {
            journal::Loaded::Known { held, unsure } => {
                self.take_in(held.unwrap_or_default(), now);
                self.damaged = unsure;
                self.blind = None;
                true
            }
            journal::Loaded::Unreadable => {
                self.blind.get_or_insert_with(|| file.to_owned());
                false
            }
        }
    }

    /// Whether a command sent at `sent` that the hub does not know may have run before the file was damaged; one that
    /// seems sent in the future was sent by a clock that tells nothing.
    fn may_have_run(&self, sent: f64, now: f64) -> bool {
        let damaged = (self.damaged).filter(|at| now - at <= COMMAND_LIFETIME_MS + CLOCKS_MS);
        damaged.is_some_and(|at| sent <= at + CLOCKS_MS || sent > now + CLOCKS_MS)
    }

    fn weight(&self) -> usize {
        (self.taken.iter())
            .filter_map(|(id, entry)| KeptEntry::of(id, entry))
            .map(|kept| serde_json::to_vec(&kept).map_or(0, |bytes| bytes.len()))
            .sum()
    }

    /// Whether another command finds room, an `urgent` one in what is reserved for it too.
    fn is_full(&self, urgent: bool) -> bool {
        let (count, bytes) = if urgent { (RESERVED, RESERVED_BYTES) } else { (0, 0) };
        self.taken.len() >= COMMANDS + count || self.weight() >= COMMAND_BYTES + bytes
    }
}

/// The commands the hub took, by id, with when they were sent.
#[derive(Default)]
pub(crate) struct Once {
    table: Mutex<Table>,
    ended: Condvar,
    journal: Journal,
}

/// Whether a command that does `action` is kept over a restart: one that only reads may simply run again.
fn lasting(action: &Action) -> bool {
    !matches!(action, Action::Fetch(_) | Action::Watch { .. })
}

/// Why a lasting command was not taken while the file of the commands could not be read or written (E477).
pub(crate) fn unkept() -> String {
    crate::agents::unkept().reason
}

/// Why a lasting command was not taken while the hub keeps as many as it may.
fn full() -> String {
    crate::agents::full().reason
}

impl Once {
    /// Every change under the lock is a single map operation, so a panic leaves no half-done entry to repair.
    fn lock(&self) -> std::sync::MutexGuard<'_, Table> {
        self.table.lock_repairing("the commands the hub took", |_| {})
    }

    /// Keeps the commands in `file` from now on, taking in those it holds whose lifetime did not end at `now`.
    pub(crate) fn keep_in(&self, file: PathBuf, now: f64) {
        let mut table = self.lock();
        let known = table.read(&file, now);
        self.journal.keep_in(file);
        if !known {
            return;
        }
        let (number, bytes) = table.snapshot();
        drop(table);
        if let Err(error) = self.journal.write_now(number, &bytes) {
            ide_core::diag::report("server", format!("the commands the iPhone sent were not kept: {error}"));
        }
    }

    fn change(&self, mut table: std::sync::MutexGuard<'_, Table>) {
        if table.blind.is_some() {
            return;
        }
        let (number, bytes) = table.snapshot();
        drop(table);
        self.journal.write_soon(number, bytes);
    }

    /// Takes command `id`, sent at `sent` in milliseconds since 1970, unless it was taken before; `now` drops those
    /// whose lifetime ended. A lasting one is on the disk before this returns, or refused; one that only reads is not
    /// kept.
    pub(crate) fn begin(&self, id: &str, (sent, now): (f64, f64), sort: Sort) -> Begun {
        if id.len() > ID_BYTES {
            return Begun::Refused(full());
        }
        let mut table = self.lock();
        let blind = table.blind.clone().filter(|_| sort != Sort::Read);
        let blind = blind.is_some_and(|file| !table.read(&file, now));
        table.taken.retain(|_, entry| now - entry.sent <= COMMAND_LIFETIME_MS);
        match table.taken.get(id).map(|entry| &entry.taken) {
            Some(Taken::Running) => return Begun::Running,
            Some(Taken::Ended { handled, written }) => return Begun::Ended(handled.clone(), *written),
            None if sort == Sort::Read => return Begun::New,
            None => {}
        }
        let urgent = sort == Sort::Urgent;
        if blind && !urgent {
            return Begun::Refused(unkept());
        }
        if !urgent && table.may_have_run(sent, now) {
            if table.is_full(false) {
                // The time of the damage says the same of it for as long as it may come.
                return Begun::Ended(Box::new(carry::unknown()), false);
            }
            // Kept as unclear, so a reconcile can claim it like any other (C25).
            let unknown = Taken::Ended {
                handled: Box::new(carry::unknown()),
                written: false,
            };
            let entry = Entry {
                sent,
                taken: unknown,
                noted: Noted::default(),
            };
            table.taken.insert(id.to_owned(), entry);
            self.change(table);
            return Begun::Ended(Box::new(carry::unknown()), false);
        }
        if table.is_full(urgent) {
            return Begun::Refused(full());
        }
        let entry = Entry {
            sent,
            taken: Taken::Running,
            noted: Noted {
                promised: true,
                ..Noted::default()
            },
        };
        table.taken.insert(id.to_owned(), entry);
        if blind {
            return Begun::New;
        }
        let (number, bytes) = table.snapshot();
        drop(table);
        if let Err(error) = self.journal.write_now(number, &bytes) {
            if urgent {
                return Begun::New;
            }
            ide_core::diag::report("server", format!("a command was not kept, so it does not run: {error}"));
            self.lock().taken.remove(id);
            self.ended.notify_all();
            return Begun::Refused(unkept());
        }
        Begun::New
    }

    /// Records how command `id` ended; one that did not run for a passing reason is forgotten, so it may come again.
    pub(crate) fn end(&self, id: &str, handled: &Handled) {
        if matches!(handled, Handled::NotRun(_)) {
            return self.drop_it(id);
        }
        let mut table = self.lock();
        let Some(entry) = table.taken.get_mut(id) else {
            return;
        };
        entry.taken = Taken::Ended {
            handled: Box::new(handled.clone()),
            written: false,
        };
        self.ended.notify_all();
        self.change(table);
    }

    /// Notes what the user lines of prompt `id`'s session were like before it goes, on the disk before this returns;
    /// a prompt whose note was not written must not go.
    pub(crate) fn note_matching(&self, id: &str, noted: Noted) -> std::io::Result<()> {
        let mut table = self.lock();
        let Some(entry) = table.taken.get_mut(id) else {
            return Ok(());
        };
        entry.noted = Noted {
            promised: entry.noted.promised,
            ..noted
        };
        let (number, bytes) = table.snapshot();
        drop(table);
        self.journal.write_now(number, &bytes)
    }

    /// How many user lines had the text of prompt `id` when it went, where that was noted.
    pub(crate) fn matching(&self, id: &str) -> Noted {
        self.lock()
            .taken
            .get(id)
            .map(|entry| entry.noted.clone())
            .unwrap_or_default()
    }

    /// Takes command `id`, whose outcome stayed unclear, to be reconciled, so only one way does it at a time (C3):
    /// false when it is not unclear now, as another way took it.
    pub(crate) fn claim(&self, id: &str) -> bool {
        let mut table = self.lock();
        let Some(entry) = table.taken.get_mut(id) else {
            return false;
        };
        if !matches!(&entry.taken, Taken::Ended { handled, .. } if matches!(**handled, Handled::Unclear(_))) {
            return false;
        }
        entry.taken = Taken::Running;
        self.change(table);
        true
    }

    /// Records that the receipt of command `id`, which ended, is in iCloud.
    pub(crate) fn written(&self, id: &str) {
        if let Some(Entry {
            taken: Taken::Ended { written, .. },
            ..
        }) = self.lock().taken.get_mut(id)
        {
            *written = true;
        }
    }

    /// Whether command `id` was taken.
    pub(crate) fn taken(&self, id: &str) -> bool {
        self.lock().taken.contains_key(id)
    }

    /// Forgets command `id`, which did not run, so it may come again.
    pub(crate) fn drop_it(&self, id: &str) {
        let mut table = self.lock();
        let dropped = table.taken.remove(id).is_some();
        self.ended.notify_all();
        if dropped {
            self.change(table);
        }
    }

    /// How command `id`, which runs, ended, waiting up to `wait`; `None` when it still runs then or was dropped.
    pub(crate) fn wait(&self, id: &str, wait: Duration) -> Option<Handled> {
        let until = Instant::now() + wait;
        let mut table = self.lock();
        loop {
            match table.taken.get(id).map(|entry| &entry.taken) {
                Some(Taken::Ended { handled, .. }) => return Some((**handled).clone()),
                Some(Taken::Running) => {}
                None => return None,
            }
            let left = until.checked_duration_since(Instant::now())?;
            table = match self.ended.wait_timeout(table, left) {
                Ok((table, _)) => table,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    /// Writes the calls' ends that wait for the disk.
    pub(crate) fn flush(&self) {
        self.journal.flush();
    }
}

#[cfg(test)]
mod tests;
