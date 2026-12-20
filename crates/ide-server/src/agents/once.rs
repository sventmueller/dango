//! Each call a Mac client sends under an id of its own runs once on the server (E424, E428), as the iPhone's commands
//! do (E416, `cloud/once.rs`): the server keeps the ids it took with the answer each got, in a file over a restart, so
//! a client that lost the answer asks again and hears it, or hears that the call still runs or ended unclear. A call
//! runs only once its id is on the disk (C6); an id is kept its whole lifetime, and while the table is full a new call
//! is refused as not run rather than an id forgotten early (C24, F12).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ide_core::LockRepairing;
use ide_core::actor::Actor;
use ide_wire::{Refusal, Reply, refusal};
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::journal::{self, Journal};

/// How long the server remembers a call, in milliseconds; a client asks again under an id only well within it.
pub(crate) const LIFETIME: u64 = 6 * 60 * 60 * 1000;
pub(crate) const LIFETIME_MS: f64 = LIFETIME as f64;

/// How many calls the server remembers at most.
pub(crate) const REMEMBERED: usize = 4096;

/// How many bytes of calls the server remembers at most, without their answers.
pub(crate) const REMEMBERED_BYTES: usize = 16 << 20;

/// What calls that stop or answer something find beyond that, so a table full of others does not hold them up.
const RESERVED: usize = 512;
const RESERVED_BYTES: usize = 1 << 20;

/// The longest key taken: the sort of the call and the client's id, of which the README promises 256 bytes.
const KEY_BYTES: usize = 256 + 32;

/// How many bytes of answers the server remembers at most, and how many of one; of a call whose answer finds no room it
/// remembers that it ran. One of no more than a few words, such as the number of a session, always finds room.
const ANSWER_BYTES: usize = 4 << 20;
const ONE_ANSWER: usize = 256 << 10;
const A_FEW_WORDS: usize = 512;

/// Why a call that was running when the server stopped is not run again.
pub(crate) const STOPPED: &str =
    "the server stopped while the request ran; whether it took effect is unknown, so it is not run again";

/// Why a call whose answer the server did not keep is not answered again.
pub(crate) const TOO_LARGE: &str =
    "the request ran, but the server did not keep its answer, which was too large; read again what it changed";

/// Why a call sent before the file of the calls was found damaged is not run (E476).
pub(crate) const LOST: &str =
    "the server lost which requests it ran; whether this one took effect is unknown, so it is not run again";

/// Why a call was not taken while the server remembers as many as it may.
pub(crate) fn full() -> Refusal {
    Refusal::coded(
        refusal::CALLS_FULL,
        t("Der Server merkt sich gerade zu viele Anfragen, deshalb lief diese nicht. Versuche es später noch einmal."),
    )
}

/// Why a call with an id above [`KEY_BYTES`] was not taken.
fn too_long() -> Refusal {
    Refusal::coded(refusal::MALFORMED, "the `once` of the call is longer than 256 bytes")
}

/// Why a call was not taken while the file of the calls could not be read or written.
pub(crate) fn unkept() -> Refusal {
    Refusal::coded(
        refusal::CALLS_UNKEPT,
        t(
            "Der Server konnte die Anfrage nicht auf seiner Festplatte sichern, deshalb lief sie nicht. Prüfe dort den freien Speicherplatz und versuche es noch einmal.",
        ),
    )
}

/// The answer to a call that may have taken effect, for this reason.
fn unclear(reason: &str) -> Reply {
    Reply::Refused(Refusal::coded(refusal::UNCLEAR, reason))
}

/// What a call found when it came.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Begun {
    /// It is new and runs now; [`Once::end`] or [`Once::drop_it`] must follow.
    New,
    Running,
    /// It ran already and got this answer.
    Ended(Box<Reply>),
    /// It was not taken and did not run, for this reason; it may come again under its id.
    Refused(Refusal),
}

/// Whether the call `key` may run again where its end is unknown: the list of the tabs, which is on the disk itself,
/// keeps the tab each of them made under its id, and a repeat finds it there.
pub(crate) fn settles_itself(key: &str) -> bool {
    (key.split_once(':')).is_some_and(|(of, _)| of == TAB_OPENED || of == TAB_STARTED)
}

/// The sort of the calls that opened a tab.
pub(crate) const TAB_OPENED: &str = "tab";
/// The sort of the calls that started one, which may go under the id of the open.
pub(crate) const TAB_STARTED: &str = "tab_start";

/// What the server knows of a prompt a call sent, which tells after a restart whether it reached its agent (F2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Prompted {
    /// Its text with its images, as `kept::noted_print` shortens it.
    pub(crate) print: String,
    /// How many user lines of its session had that print before it went.
    pub(crate) before: usize,
    /// The session it went to; `None` from a server that did not keep that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<u64>,
}

/// A client's clock against the server's: the ids of a client's calls say when they were made by its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Clock {
    /// What to add to the client's time, in milliseconds.
    behind: f64,
    /// How far that may be off, in milliseconds.
    within: f64,
    /// When the client told its time, in milliseconds since 1970: what it made later by its clock was made after that.
    told: Option<f64>,
}

impl Clock {
    /// The clock of a client that does not tell its time; most computers keep theirs far closer than this.
    pub(crate) const UNKNOWN: Clock = Clock {
        behind: 0.0,
        within: 10.0 * 60.0 * 1000.0,
        told: None,
    };

    /// The clock of a client that told `theirs` in a message that arrived at `now`; the way took up to the handshake's
    /// time limit, and either clock may have been set since.
    pub(crate) fn told(theirs: u64, now: f64) -> Clock {
        Clock {
            behind: now - theirs as f64,
            within: 30.0 * 1000.0,
            told: Some(now),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    key: String,
    /// When the server took it, in milliseconds since 1970.
    at: f64,
    /// Its answer, `None` while it runs.
    #[serde(deserialize_with = "ide_wire::kept::reply")]
    reply: Option<Reply>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prompt: Option<Prompted>,
    /// Who made it (E485); `None` from a server that did not keep that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<Actor>,
    /// How many bytes its answer takes, and the rest of it.
    #[serde(skip)]
    weight: (usize, usize),
}

impl Entry {
    fn new(key: &str, at: f64, by: Option<Actor>, reply: Option<Reply>) -> Entry {
        let entry = Entry {
            key: key.to_owned(),
            at,
            reply,
            prompt: None,
            by,
            weight: (0, 0),
        };
        entry.weighed()
    }

    /// With its weight as it is now.
    fn weighed(mut self) -> Entry {
        let bytes = |entry: &Entry| serde_json::to_vec(entry).map_or(0, |bytes| bytes.len());
        let whole = bytes(&self);
        let reply = self.reply.take();
        let without = bytes(&self);
        self.reply = reply;
        self.weight = (whole.saturating_sub(without), without);
        self
    }

    fn stands(&self) -> Begun {
        (self.reply.clone()).map_or(Begun::Running, |reply| Begun::Ended(Box::new(reply)))
    }
}

#[derive(Default)]
struct Table {
    taken: HashMap<String, Entry>,
    /// Rises with every change, so the writer lands the newest state only.
    number: u64,
    /// The file could not be read, so what it holds is unknown: no call that changes anything is taken until it is.
    blind: Option<PathBuf>,
    /// When the file was found damaged: a call from before it that the table does not know may have run (E476).
    unsure: Option<f64>,
}

impl Table {
    fn snapshot(&mut self) -> (u64, Vec<u8>) {
        self.number += 1;
        let kept: Vec<&Entry> = self.taken.values().collect();
        (self.number, serde_json::to_vec(&kept).unwrap_or_default())
    }

    fn take_in(&mut self, kept: Vec<Entry>, now: f64) {
        let kept = kept.into_iter().filter(|entry| now - entry.at <= LIFETIME_MS);
        for mut entry in kept.filter(|entry| entry.reply.is_some() || !settles_itself(&entry.key)) {
            (entry.reply).get_or_insert_with(|| unclear(STOPPED));
            self.taken.entry(entry.key.clone()).or_insert_with(|| entry.weighed());
        }
    }

    /// Reads `file`, or again the one that could not be read, at `now`; whether what it holds is known now.
    fn read(&mut self, file: &Path, now: f64) -> bool {
        match journal::load::<Vec<Entry>>(file, now, LIFETIME_MS) {
            journal::Loaded::Known { held, unsure } => {
                self.take_in(held.unwrap_or_default(), now);
                self.unsure = unsure;
                self.blind = None;
                true
            }
            journal::Loaded::Unreadable => {
                self.blind = Some(file.to_owned());
                false
            }
        }
    }

    /// Whether call `key`, which the table does not know, may have run before the file that held it was damaged; one
    /// that seems made in the future was made by a clock that tells nothing.
    fn may_have_run(&self, key: &str, now: f64, clock: Clock) -> bool {
        let Some(at) = (self.unsure).filter(|at| now - at <= LIFETIME_MS && !settles_itself(key)) else {
            return false;
        };
        made_at(key).is_none_or(|made| {
            let made = made + clock.behind;
            let told_before = (clock.told).is_some_and(|told| told >= at && made >= told);
            made > now + clock.within || (made <= at + clock.within && !told_before)
        })
    }

    /// Whether `entry` finds room, one of an `urgent` call also in what is kept for those.
    fn has_room(&self, entry: &Entry, urgent: bool) -> bool {
        let bytes: usize = self.taken.values().map(|entry| entry.weight.1).sum();
        let (calls, most) = match urgent {
            true => (REMEMBERED + RESERVED, REMEMBERED_BYTES + RESERVED_BYTES),
            false => (REMEMBERED, REMEMBERED_BYTES),
        };
        self.taken.len() < calls && bytes + entry.weight.1 <= most
    }
}

/// When the client made the id in `key`, in milliseconds since 1970, as the id begins with it before a dash or as a
/// [`ide_thread::ThreadId`] carries it; `None` for an id that does not say.
fn made_at(key: &str) -> Option<f64> {
    let first = key.split_once(':').map_or(key, |(_, once)| once).split_once('-');
    if let Some(millis) = first
        .filter(|(millis, _)| millis.len() == 13)
        .and_then(|(millis, _)| millis.parse::<u64>().ok())
    {
        return Some(millis as f64);
    }
    let nanos = (key.split(['-', ':'])).find_map(|part| {
        let digits = part.strip_prefix('t').filter(|digits| digits.len() >= 14)?;
        u64::from_str_radix(digits, 16).ok()
    })?;
    Some(nanos as f64 / 1e6)
}

/// The calls the server took under the clients' ids.
#[derive(Default)]
pub(crate) struct Once {
    table: Mutex<Table>,
    journal: Journal,
}

impl Once {
    fn lock(&self) -> std::sync::MutexGuard<'_, Table> {
        self.table.lock_repairing("the calls the clients sent once", |_| {})
    }

    /// Keeps the calls in `file` from now on, taking in those it holds that did not expire at `now`; one that ran
    /// when the file was written ended unclear. A file that cannot be read is not written over (C25).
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
            ide_core::diag::report(
                "server",
                format!("the calls the clients sent once were not kept: {error}"),
            );
        }
    }

    /// Takes the call `key` of `by`, made by `clock`, at `now`, in milliseconds since 1970, unless it was taken before;
    /// a new one is on the disk before this returns, or it is refused.
    pub(crate) fn begin(&self, key: &str, now: f64, clock: Clock, by: Option<Actor>) -> Begun {
        self.take(key, now, clock, by, false)
    }

    /// [`Once::begin`] for a call that stops or answers something, which a disk that fails does not hold up, nor a table
    /// full of other calls.
    pub(crate) fn begin_urgent(&self, key: &str, now: f64, clock: Clock, by: Option<Actor>) -> Begun {
        self.take(key, now, clock, by, true)
    }

    fn take(&self, key: &str, now: f64, clock: Clock, by: Option<Actor>, urgent: bool) -> Begun {
        let mut table = self.lock();
        if let Some(file) = table.blind.clone()
            && !table.read(&file, now)
            && !urgent
        {
            return Begun::Refused(unkept());
        }
        table.taken.retain(|_, entry| now - entry.at <= LIFETIME_MS);
        if let Some(entry) = table.taken.get(key) {
            return entry.stands();
        }
        if key.len() > KEY_BYTES {
            return Begun::Refused(too_long());
        }
        if table.may_have_run(key, now, clock) {
            let reply = unclear(LOST);
            let entry = Entry::new(key, now, by, Some(reply.clone()));
            // Without room a repeat is judged anew by the time its id was made, which tells the same.
            if table.has_room(&entry, urgent) {
                table.taken.insert(key.to_owned(), entry);
                self.change(table);
            }
            return Begun::Ended(Box::new(reply));
        }
        let entry = Entry::new(key, now, by, None);
        if !table.has_room(&entry, urgent) {
            return Begun::Refused(full());
        }
        table.taken.insert(key.to_owned(), entry);
        if table.blind.is_some() {
            return Begun::New;
        }
        let (number, bytes) = table.snapshot();
        drop(table);
        if let Err(error) = self.journal.write_now(number, &bytes) {
            if urgent {
                return Begun::New;
            }
            ide_core::diag::report("server", format!("a call was not kept, so it does not run: {error}"));
            self.lock().taken.remove(key);
            return Begun::Refused(unkept());
        }
        Begun::New
    }

    /// How call `key`, made by `clock`, stands at `now`, without taking it; `None` where the server does not know it.
    pub(crate) fn look(&self, key: &str, now: f64, clock: Clock) -> Option<Begun> {
        let mut table = self.lock();
        if let Some(file) = table.blind.clone()
            && !table.read(&file, now)
        {
            return Some(Begun::Refused(unkept()));
        }
        if let Some(entry) = table.taken.get(key).filter(|entry| now - entry.at <= LIFETIME_MS) {
            return Some(entry.stands());
        }
        (table.may_have_run(key, now, clock)).then(|| Begun::Ended(Box::new(unclear(LOST))))
    }

    fn change(&self, mut table: std::sync::MutexGuard<'_, Table>) {
        if table.blind.is_some() {
            return;
        }
        let (number, bytes) = table.snapshot();
        drop(table);
        self.journal.write_soon(number, bytes);
    }

    /// Records the answer of call `key`; of one that finds no room, only that the call ran.
    pub(crate) fn end(&self, key: &str, reply: &Reply) {
        let mut table = self.lock();
        let others: usize = table.taken.values().map(|entry| entry.weight.0).sum();
        if let Some(mut entry) = table.taken.remove(key) {
            entry.reply = Some(reply.clone());
            entry = entry.weighed();
            let is_full = others + entry.weight.0 > ANSWER_BYTES && entry.weight.0 > A_FEW_WORDS;
            if entry.weight.0 > ONE_ANSWER || is_full {
                entry.reply = Some(unclear(TOO_LARGE));
                entry = entry.weighed();
            }
            table.taken.insert(key.to_owned(), entry);
        }
        self.change(table);
    }

    /// Notes what call `key`, which runs, sent as a prompt. The note may follow on the disk, as the prompt itself is
    /// there before it goes.
    pub(crate) fn note_prompt(&self, key: &str, prompt: Prompted) {
        let mut table = self.lock();
        let Some(mut entry) = table.taken.remove(key) else {
            return;
        };
        entry.prompt = Some(prompt);
        table.taken.insert(key.to_owned(), entry.weighed());
        self.change(table);
    }

    /// What call `key` sent as a prompt, where it noted it.
    pub(crate) fn prompt(&self, key: &str) -> Option<Prompted> {
        self.lock().taken.get(key).and_then(|entry| entry.prompt.clone())
    }

    /// Forgets call `key`, which did not run, so it may come again.
    pub(crate) fn drop_it(&self, key: &str) {
        let mut table = self.lock();
        table.taken.remove(key);
        self.change(table);
    }

    /// Forgets call `key` where it ended as `reply`, so it may come again.
    pub(crate) fn drop_ended(&self, key: &str, reply: &Reply) {
        let mut table = self.lock();
        if (table.taken.get(key)).is_some_and(|entry| entry.reply.as_ref() == Some(reply)) {
            table.taken.remove(key);
            self.change(table);
        }
    }

    /// Writes the calls' ends that wait for the disk.
    pub(crate) fn flush(&self) {
        self.journal.flush();
    }
}

#[cfg(test)]
mod tests;
