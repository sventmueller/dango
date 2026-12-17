//! Each call a Mac client sends under an id of its own runs once on the server (E424, E428), as the iPhone's commands
//! do (E416, `cloud/once.rs`): the server keeps the ids it took with the answer each got, in a file over a restart, so
//! a client that lost the answer asks again and hears it, or hears that the call still runs or ended unclear. A call
//! runs only once its id is on the disk (C6); an id is kept its whole lifetime, and while the table is full a new call
//! is refused as not run rather than an id forgotten early (C24, F12).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use ide_core::LockRepairing;
use ide_wire::Reply;
use serde::{Deserialize, Serialize};

use crate::journal::{self, Journal};

/// How long the server remembers a call, in milliseconds; a client asks again under an id only well within it.
pub(crate) const LIFETIME_MS: f64 = 6.0 * 60.0 * 60.0 * 1000.0;

/// How many calls the server remembers at most.
pub(crate) const REMEMBERED: usize = 4096;

/// How many bytes of answers the server remembers at most.
pub(crate) const REMEMBERED_BYTES: usize = 16 << 20;

/// Why a call that was running when the server stopped is not run again.
pub(crate) const STOPPED: &str =
    "the server stopped while the request ran; whether it took effect is unknown, so it is not run again";

/// Why a call was not taken while the server remembers as many as it may.
pub(crate) const FULL: &str = "the server holds too many requests to remember another; it did not run, try again later";

/// Why a call was not taken while the file of the calls could not be read or written.
pub(crate) const UNKEPT: &str =
    "the server could not keep the request on its disk, so it did not run; try again once the disk takes it";

/// What a call found when it came.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Begun {
    /// It is new and runs now; [`Once::end`] or [`Once::drop_it`] must follow.
    New,
    Running,
    /// It ran already and got this answer.
    Ended(Box<Reply>),
    /// It was not taken and did not run, for this reason; it may come again under its id.
    Refused(&'static str),
}

/// What the server knows of a prompt a call sent, which tells after a restart whether it reached its agent (F2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Prompted {
    /// Its text with its images, as `count_lines` compares it.
    pub(crate) print: String,
    /// How many user lines of its session had that print before it went.
    pub(crate) before: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    key: String,
    /// When the server took it, in milliseconds since 1970.
    at: f64,
    /// Its answer, `None` while it runs.
    reply: Option<Reply>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prompt: Option<Prompted>,
}

impl Entry {
    fn weight(&self) -> usize {
        serde_json::to_vec(self).map_or(0, |bytes| bytes.len())
    }
}

#[derive(Default)]
struct Table {
    taken: HashMap<String, Entry>,
    /// Rises with every change, so the writer lands the newest state only.
    number: u64,
    /// The file could not be read, so what it holds is unknown: no call that changes anything is taken until it is.
    blind: Option<PathBuf>,
}

impl Table {
    fn snapshot(&mut self) -> (u64, Vec<u8>) {
        self.number += 1;
        let kept: Vec<&Entry> = self.taken.values().collect();
        (self.number, serde_json::to_vec(&kept).unwrap_or_default())
    }

    fn take_in(&mut self, kept: Vec<Entry>, now: f64) {
        for mut entry in kept.into_iter().filter(|entry| now - entry.at <= LIFETIME_MS) {
            entry.reply.get_or_insert_with(|| Reply::Unclear {
                reason: STOPPED.to_owned(),
            });
            self.taken.entry(entry.key.clone()).or_insert(entry);
        }
    }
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
        match journal::read::<Vec<Entry>>(&file) {
            journal::Read::Held(kept) => table.take_in(kept, now),
            journal::Read::Missing | journal::Read::Damaged => {}
            journal::Read::Unreadable => {
                table.blind = Some(file.clone());
                self.journal.keep_in(file);
                return;
            }
        }
        self.journal.keep_in(file);
        let (number, bytes) = table.snapshot();
        drop(table);
        if let Err(error) = self.journal.write_now(number, &bytes) {
            ide_core::diag::report(
                "server",
                format!("the calls the clients sent once were not kept: {error}"),
            );
        }
    }

    /// Reads the file again that could not be read, `now` in milliseconds since 1970; whether it is known now.
    fn see(&self, table: &mut Table, now: f64) -> bool {
        let Some(file) = table.blind.clone() else {
            return true;
        };
        match journal::read::<Vec<Entry>>(&file) {
            journal::Read::Held(kept) => table.take_in(kept, now),
            journal::Read::Missing | journal::Read::Damaged => {}
            journal::Read::Unreadable => return false,
        }
        table.blind = None;
        true
    }

    /// Takes the call `key` at `now`, in milliseconds since 1970, unless it was taken before; a new one is on the
    /// disk before this returns, or it is refused.
    pub(crate) fn begin(&self, key: &str, now: f64) -> Begun {
        let mut table = self.lock();
        if !self.see(&mut table, now) {
            return Begun::Refused(UNKEPT);
        }
        table.taken.retain(|_, entry| now - entry.at <= LIFETIME_MS);
        if let Some(entry) = table.taken.get(key) {
            return (entry.reply.clone()).map_or(Begun::Running, |reply| Begun::Ended(Box::new(reply)));
        }
        let bytes: usize = table.taken.values().map(Entry::weight).sum();
        if table.taken.len() >= REMEMBERED || bytes >= REMEMBERED_BYTES {
            return Begun::Refused(FULL);
        }
        let entry = Entry {
            key: key.to_owned(),
            at: now,
            reply: None,
            prompt: None,
        };
        table.taken.insert(key.to_owned(), entry);
        let (number, bytes) = table.snapshot();
        drop(table);
        if let Err(error) = self.journal.write_now(number, &bytes) {
            ide_core::diag::report("server", format!("a call was not kept, so it does not run: {error}"));
            self.lock().taken.remove(key);
            return Begun::Refused(UNKEPT);
        }
        Begun::New
    }

    fn change(&self, change: impl FnOnce(&mut Table)) {
        let mut table = self.lock();
        change(&mut table);
        let (number, bytes) = table.snapshot();
        drop(table);
        self.journal.write_soon(number, bytes);
    }

    /// Records the answer of call `key`.
    pub(crate) fn end(&self, key: &str, reply: &Reply) {
        self.change(|table| {
            if let Some(entry) = table.taken.get_mut(key) {
                entry.reply = Some(reply.clone());
            }
        });
    }

    /// Notes what call `key`, which runs, sent as a prompt; the note is on the disk before it returns, as the prompt
    /// goes right after.
    pub(crate) fn note_prompt(&self, key: &str, prompt: Prompted) {
        let mut table = self.lock();
        let Some(entry) = table.taken.get_mut(key) else {
            return;
        };
        entry.prompt = Some(prompt);
        let (number, bytes) = table.snapshot();
        drop(table);
        if let Err(error) = self.journal.write_now(number, &bytes) {
            ide_core::diag::report("server", format!("a prompt's note was not kept: {error}"));
        }
    }

    /// What call `key` sent as a prompt, where it noted it.
    pub(crate) fn prompt(&self, key: &str) -> Option<Prompted> {
        self.lock().taken.get(key).and_then(|entry| entry.prompt.clone())
    }

    /// Forgets call `key`, which did not run, so it may come again.
    pub(crate) fn drop_it(&self, key: &str) {
        self.change(|table| {
            table.taken.remove(key);
        });
    }

    /// Writes the calls' ends that wait for the disk.
    pub(crate) fn flush(&self) {
        self.journal.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_runs_once_and_a_repeat_hears_how_it_stands() {
        let once = Once::default();
        assert_eq!(once.begin("c-1", 0.0), Begun::New);
        assert_eq!(once.begin("c-1", 1.0), Begun::Running);
        once.end("c-1", &Reply::Done);
        assert_eq!(once.begin("c-1", 2.0), Begun::Ended(Box::new(Reply::Done)));
        once.drop_it("c-1");
        assert_eq!(
            once.begin("c-1", 3.0),
            Begun::New,
            "a call that did not run may come again"
        );
        assert_eq!(
            once.begin("c-1", 4.0 + LIFETIME_MS),
            Begun::New,
            "an expired id is forgotten"
        );
    }

    #[test]
    fn a_full_table_refuses_a_new_call_rather_than_forget_one_in_its_lifetime() {
        let once = Once::default();
        assert_eq!(once.begin("running", 0.0), Begun::New);
        for n in 1..REMEMBERED {
            let key = format!("c-{n}");
            assert_eq!(once.begin(&key, n as f64), Begun::New);
            once.end(&key, &Reply::Done);
        }
        assert_eq!(once.begin("new", 1e6), Begun::Refused(FULL), "not run, may come again");
        assert_eq!(
            once.begin("c-1", 1e6),
            Begun::Ended(Box::new(Reply::Done)),
            "no id is forgotten early"
        );
        assert_eq!(once.begin("running", 1e6), Begun::Running);
        assert_eq!(
            once.begin("new", 1.0 + LIFETIME_MS),
            Begun::New,
            "room once ids expired"
        );
    }

    #[test]
    fn a_restart_answers_what_ended_as_it_did_and_what_ran_as_unclear() {
        let scratch = ide_core::testing::Scratch::new("server-session-once");
        let file = scratch.path().join("server-session-commands.json");
        let before = Once::default();
        before.keep_in(file.clone(), 0.0);
        assert_eq!(before.begin("running", 0.0), Begun::New);
        assert_eq!(before.begin("done", 0.0), Begun::New);
        before.end("done", &Reply::Answer(Some("1".into())));
        before.flush();

        let after = Once::default();
        after.keep_in(file.clone(), 10.0);
        assert_eq!(
            after.begin("done", 10.0),
            Begun::Ended(Box::new(Reply::Answer(Some("1".into()))))
        );
        assert_eq!(
            after.begin("running", 10.0),
            Begun::Ended(Box::new(Reply::Unclear {
                reason: STOPPED.to_owned()
            }))
        );

        std::fs::write(&file, b"{damaged").unwrap();
        let damaged = Once::default();
        damaged.keep_in(file.clone(), 10.0);
        assert!(
            ide_core::atomic_write::bad_copy(&file).exists(),
            "a copy of what it held is kept"
        );
        assert_eq!(damaged.begin("done", 10.0), Begun::New);
    }

    #[test]
    fn a_call_runs_only_once_its_id_is_on_the_disk_and_an_unreadable_file_is_not_written_over() {
        let scratch = ide_core::testing::Scratch::new("server-session-once-disk");
        let file = scratch.path().join("calls.json");
        std::fs::create_dir(&file).unwrap();
        let once = Once::default();
        once.keep_in(file.clone(), 0.0);
        assert_eq!(
            once.begin("c-1", 0.0),
            Begun::Refused(UNKEPT),
            "the kept ids are unknown"
        );
        assert!(file.is_dir(), "nothing was written over it");
        std::fs::remove_dir(&file).unwrap();
        assert_eq!(once.begin("c-1", 0.0), Begun::New, "taken once the file reads");

        let locked = scratch.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o500)).unwrap();
        let once = Once::default();
        once.keep_in(locked.join("calls.json"), 0.0);
        assert_eq!(
            once.begin("c-2", 0.0),
            Begun::Refused(UNKEPT),
            "not run without its id on the disk"
        );
        assert_eq!(
            once.begin("c-2", 0.0),
            Begun::Refused(UNKEPT),
            "and not counted as running"
        );
    }

    #[test]
    fn a_prompts_note_is_kept_over_a_restart() {
        let scratch = ide_core::testing::Scratch::new("server-session-once-prompt");
        let file = scratch.path().join("calls.json");
        let before = Once::default();
        before.keep_in(file.clone(), 0.0);
        assert_eq!(before.begin("p", 0.0), Begun::New);
        let prompt = Prompted {
            print: "words".into(),
            before: 2,
        };
        before.note_prompt("p", prompt.clone());
        let after = Once::default();
        after.keep_in(file, 1.0);
        assert_eq!(after.prompt("p"), Some(prompt));
    }
}
