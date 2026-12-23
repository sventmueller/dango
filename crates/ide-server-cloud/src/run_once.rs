//! Each command of the iPhone runs once on the server (E410), whether it comes the direct way, through iCloud or both:
//! the hub keeps the commands it took by their ids, with how each ended, as long as a command lives, and keeps them in
//! a file so a restart neither runs one again nor forgets one that was running (E416). A lasting command runs only once
//! its id is on the disk (C6); one that only reads is not kept at all (F23). A file that cannot be read is not written
//! over, and lasting commands wait until it reads (C25). [`ide_server_common::kept_calls`] is the table, as for the calls
//! of a Mac client.

use std::path::PathBuf;
use std::sync::{Condvar, MutexGuard};
use std::time::{Duration, Instant};

use ide_companion::{Action, COMMAND_LIFETIME_MS, Detail};
use ide_server_common::journal::Record;
use ide_server_common::kept_calls::{self, Calls, Room};
use serde::{Deserialize, Serialize};

use crate::outcome::{self as carry, Handled};

/// How many commands the hub keeps at most.
pub const COMMANDS: usize = 4096;

/// How many bytes of answers the hub keeps at most.
pub const COMMAND_BYTES: usize = 16 << 20;

/// What commands that stop or answer an agent find beyond that.
const RESERVED: usize = 512;
const RESERVED_BYTES: usize = 1 << 20;

/// The longest id taken; the iPhone's are a few dozen bytes.
const ID_BYTES: usize = 256;

/// How the hub takes a command, by what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// It only reads, so it may run again and is not kept.
    Read,
    /// It runs only once its id is on the disk.
    Lasting,
    /// It stops an agent or answers it, which nothing the hub lost or cannot keep holds up: carrying it out compares it
    /// with what runs or waits by then.
    Urgent,
}

impl Sort {
    pub fn of(action: &Action) -> Sort {
        match action {
            Action::Stop { .. } | Action::StopTask { .. } | Action::Answer { .. } => Sort::Urgent,
            action if lasting(action) => Sort::Lasting,
            _ => Sort::Read,
        }
    }
}

/// How far the sending time of a command may be off from the server's clock, in milliseconds: the iPhone corrects its
/// own by at most this much (`ide-companion-ios`, `clock.rs`), and one that measured nothing yet not at all.
pub const CLOCKS_MS: f64 = 5.0 * 60.0 * 1000.0;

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
    /// How many bytes it takes in the file.
    weight: usize,
}

impl Entry {
    fn new(id: &str, sent: f64, taken: Taken, noted: Noted) -> Entry {
        let entry = Entry {
            sent,
            taken,
            noted,
            weight: 0,
        };
        entry.weighed(id)
    }

    /// The command `id` with its weight as it is now.
    fn weighed(mut self, id: &str) -> Entry {
        let kept = KeptEntry::of(id, &self).and_then(|kept| serde_json::to_vec(&kept).ok());
        self.weight = kept.map_or(0, |bytes| bytes.len());
        self
    }
}

/// What a prompt's session's user lines were like when it went: how many showed its text as the iPhone sees it, and
/// how many had its print, its text and its images' bytes (C20).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Noted {
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "matching")]
    pub shown: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printed: Option<usize>,
    /// Whether its prompt is noted on the disk before it goes, so an entry without a note proves none went (F8).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub promised: bool,
}

impl Noted {
    /// Whether the command's prompt provably never went to an agent.
    pub fn none_went(&self) -> bool {
        self.promised && self.shown.is_none() && self.print.is_none()
    }
}

/// What a command found when it came.
#[derive(Debug, Clone, PartialEq)]
pub enum Begun {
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

    fn entry(self) -> Entry {
        let handled = match self.outcome {
            Kept::Running => carry::unknown(),
            Kept::Done => Handled::Done,
            Kept::Silent => Handled::Silent,
            Kept::Detail(detail) => Handled::Detail(*detail),
            Kept::Refused(why) => Handled::Refused(why),
            Kept::Unclear(why) => Handled::Unclear(why),
        };
        // Its receipt is written again, as whether the last one reached iCloud is not kept.
        let taken = Taken::Ended {
            handled: Box::new(handled),
            written: false,
        };
        Entry::new(&self.id, self.sent, taken, self.noted)
    }
}

impl Record for KeptEntry {
    fn key(&self) -> &str {
        &self.id
    }
}

impl kept_calls::Entry for Entry {
    type Kept = KeptEntry;

    const WHAT: &'static str = "the commands the iPhone sent";
    const LIFETIME_MS: f64 = COMMAND_LIFETIME_MS;
    const UNSURE_MS: f64 = COMMAND_LIFETIME_MS + CLOCKS_MS;
    const ROOM: Room = Room {
        calls: COMMANDS,
        bytes: COMMAND_BYTES,
    };
    const RESERVED: Room = Room {
        calls: RESERVED,
        bytes: RESERVED_BYTES,
    };

    fn at(&self) -> f64 {
        self.sent
    }

    fn weight(&self) -> usize {
        self.weight
    }

    fn kept(&self, id: &str) -> Option<KeptEntry> {
        KeptEntry::of(id, self)
    }

    fn after_restart(kept: KeptEntry) -> Option<Entry> {
        Some(kept.entry())
    }
}

type Table = kept_calls::Table<Entry>;

/// Whether a command sent at `sent` that the hub does not know may have run before the file was damaged; one that seems
/// sent in the future was sent by a clock that tells nothing.
fn may_have_run(table: &Table, sent: f64, now: f64) -> bool {
    (table.unsure(now)).is_some_and(|at| sent <= at + CLOCKS_MS || sent > now + CLOCKS_MS)
}

/// The commands the hub took, by id, with when they were sent.
#[derive(Default)]
pub struct Once {
    calls: Calls<Entry>,
    ended: Condvar,
}

/// Whether a command that does `action` is kept over a restart: one that only reads may simply run again.
fn lasting(action: &Action) -> bool {
    !matches!(action, Action::Fetch(_) | Action::Watch { .. })
}

/// Why a lasting command was not taken while the file of the commands could not be read or written (E477).
pub fn unkept() -> String {
    ide_server_agents::run_once::unkept().reason
}

/// Why a lasting command was not taken while the hub keeps as many as it may.
fn full() -> String {
    ide_server_agents::run_once::full().reason
}

impl Once {
    fn lock(&self) -> MutexGuard<'_, Table> {
        self.calls.lock()
    }

    /// Keeps the commands in `file` from now on, taking in those it holds whose lifetime did not end at `now`.
    pub fn keep_in(&self, file: PathBuf, now: f64) {
        self.calls.keep_in(file, now);
    }

    /// Takes command `id`, sent at `sent` in milliseconds since 1970, unless it was taken before; `now` drops those
    /// whose lifetime ended. A lasting one is on the disk before this returns, or refused; one that only reads is not
    /// kept.
    pub fn begin(&self, id: &str, (sent, now): (f64, f64), sort: Sort) -> Begun {
        if id.len() > ID_BYTES {
            return Begun::Refused(full());
        }
        let mut table = self.lock();
        let known = sort == Sort::Read || self.calls.is_known(&mut table, now);
        table.expire(now);
        match table.taken.get(id).map(|entry| &entry.taken) {
            Some(Taken::Running) => return Begun::Running,
            Some(Taken::Ended { handled, written }) => return Begun::Ended(handled.clone(), *written),
            None if sort == Sort::Read => return Begun::New,
            None => {}
        }
        let urgent = sort == Sort::Urgent;
        if !known && !urgent {
            return Begun::Refused(unkept());
        }
        if !urgent && may_have_run(&table, sent, now) {
            // Kept as unclear, so a reconcile can claim it like any other (C25).
            let unknown = Taken::Ended {
                handled: Box::new(carry::unknown()),
                written: false,
            };
            let entry = Entry::new(id, sent, unknown, Noted::default());
            // Without room the time of the damage says the same of it for as long as it may come.
            if table.has_room(&entry, false) {
                table.taken.insert(id.to_owned(), entry);
                self.calls.change(table, id);
            }
            return Begun::Ended(Box::new(carry::unknown()), false);
        }
        let noted = Noted {
            promised: true,
            ..Noted::default()
        };
        let entry = Entry::new(id, sent, Taken::Running, noted);
        if !table.has_room(&entry, urgent) {
            return Begun::Refused(full());
        }
        if let Err(error) = self.calls.take(table, id, entry, urgent) {
            ide_core::diag::report("server", format!("a command was not kept, so it does not run: {error}"));
            self.ended.notify_all();
            return Begun::Refused(unkept());
        }
        Begun::New
    }

    /// Records how command `id` ended; one that did not run for a passing reason is forgotten, so it may come again.
    pub fn end(&self, id: &str, handled: &Handled) {
        if matches!(handled, Handled::NotRun(_)) {
            return self.drop_it(id);
        }
        let mut table = self.lock();
        let Some(entry) = table.taken.remove(id) else {
            return;
        };
        let taken = Taken::Ended {
            handled: Box::new(handled.clone()),
            written: false,
        };
        let entry = Entry::new(id, entry.sent, taken, entry.noted);
        table.taken.insert(id.to_owned(), entry);
        self.ended.notify_all();
        self.calls.change(table, id);
    }

    /// Notes what the user lines of prompt `id`'s session were like before it goes, on the disk before this returns;
    /// a prompt whose note was not written must not go.
    pub fn note_matching(&self, id: &str, noted: Noted) -> std::io::Result<()> {
        let mut table = self.lock();
        let Some(entry) = table.taken.remove(id) else {
            return Ok(());
        };
        let noted = Noted {
            promised: entry.noted.promised,
            ..noted
        };
        let entry = Entry::new(id, entry.sent, entry.taken, noted);
        table.taken.insert(id.to_owned(), entry);
        self.calls.change_now(table, id)
    }

    /// How many user lines had the text of prompt `id` when it went, where that was noted.
    pub fn matching(&self, id: &str) -> Noted {
        self.lock()
            .taken
            .get(id)
            .map(|entry| entry.noted.clone())
            .unwrap_or_default()
    }

    /// Takes command `id`, whose outcome stayed unclear, to be reconciled, so only one way does it at a time (C3):
    /// false when it is not unclear now, as another way took it.
    pub fn claim(&self, id: &str) -> bool {
        let mut table = self.lock();
        let Some(entry) = table.taken.get_mut(id) else {
            return false;
        };
        if !matches!(&entry.taken, Taken::Ended { handled, .. } if matches!(**handled, Handled::Unclear(_))) {
            return false;
        }
        entry.taken = Taken::Running;
        self.calls.change(table, id);
        true
    }

    /// Records that the receipt of command `id`, which ended, is in iCloud.
    pub fn written(&self, id: &str) {
        if let Some(Entry {
            taken: Taken::Ended { written, .. },
            ..
        }) = self.lock().taken.get_mut(id)
        {
            *written = true;
        }
    }

    /// Whether command `id` was taken.
    pub fn taken(&self, id: &str) -> bool {
        self.lock().taken.contains_key(id)
    }

    /// Forgets command `id`, which did not run, so it may come again.
    pub fn drop_it(&self, id: &str) {
        let mut table = self.lock();
        let dropped = table.taken.remove(id).is_some();
        self.ended.notify_all();
        if dropped {
            self.calls.change(table, id);
        }
    }

    /// How command `id`, which runs, ended, waiting up to `wait`; `None` when it still runs then or was dropped.
    pub fn wait(&self, id: &str, wait: Duration) -> Option<Handled> {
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
    pub fn flush(&self) {
        self.calls.flush();
    }
}

#[cfg(test)]
mod tests;
