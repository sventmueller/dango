//! The commands this Mac took, by id, with how each ended, as long as a command lives: one read again, before its
//! record is gone or because the iPhone sent it again under its id (E412), runs once and is answered as it ended. The
//! lasting ones are kept in a file next to the instance's slot, so a relaunch neither runs one again nor forgets one
//! that was running, which counts as unclear then.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_companion::{Action, COMMAND_LIFETIME_MS, Command};
use ide_core::explain::Explained;
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::answer::Failed;

/// How long after its last answer a command read again is answered again, so the reads until its record is gone
/// write no receipt each.
const AGAIN_AFTER_MS: f64 = 5_000.0;

/// How a command ended, as the file keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kept {
    Running,
    Done,
    Refused(String),
    Unclear(String),
    /// A prompt that ran when the app quit, whose thread tells whether it arrived once the iPhone asks again (F17).
    Reconcile,
}

impl Kept {
    fn of(result: &Result<(), Failed>) -> Kept {
        match result {
            Ok(()) => Kept::Done,
            Err(Failed::Refused(why)) => Kept::Refused(why.0.clone()),
            Err(Failed::Unclear(why)) => Kept::Unclear(why.0.clone()),
        }
    }

    /// The answer it gives again; none while it runs.
    pub(crate) fn result(&self) -> Option<Result<(), Failed>> {
        match self {
            Kept::Running | Kept::Reconcile => None,
            Kept::Done => Some(Ok(())),
            Kept::Refused(why) => Some(Err(Failed::Refused(Explained(why.clone())))),
            Kept::Unclear(why) => Some(Err(Failed::Unclear(Explained(why.clone())))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct KeptEntry {
    id: String,
    sent: f64,
    outcome: Kept,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prompt: Option<Noted>,
}

/// What a prompt's thread held before it went: its tab, its text and how many user lines had that text, so that one
/// whose outcome is unclear after a relaunch is reconciled against the thread rather than run again (F17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Noted {
    pub(crate) session: String,
    pub(crate) text: String,
    pub(crate) before: usize,
}

#[derive(Debug)]
struct Entry {
    sent: f64,
    /// Whether it outlives a relaunch.
    lasting: bool,
    outcome: Kept,
    /// When it was last answered in this run, in milliseconds since 1970.
    answered: Option<f64>,
    prompt: Option<Noted>,
}

/// What a command found when it was read.
#[derive(Debug, PartialEq)]
pub(crate) enum Begun {
    /// It is new and runs now.
    New,
    /// It runs, or was answered a moment ago; nothing to do.
    Busy,
    /// It ended so already and is answered again.
    Ended(Result<(), Failed>),
    /// It only read and ended; its record is deleted without a new answer, which would lack its detail.
    Read,
    /// It is a prompt that ran when the app quit, to be reconciled against its thread as noted (F17).
    Reconcile(Noted),
}

/// Whether a command that does `action` is kept over a relaunch: one that only reads may simply run again.
pub(crate) fn lasting(action: &Action) -> bool {
    !matches!(action, Action::Fetch(_) | Action::Watch { .. })
}

/// The commands this Mac took, by id.
#[derive(Default)]
pub(crate) struct Ran {
    taken: HashMap<String, Entry>,
    /// The file the lasting ones are kept in, once the link has one.
    file: Option<PathBuf>,
}

impl Ran {
    /// Takes `command` at `now` unless it was taken before, dropping those whose lifetime ended.
    pub(crate) fn begin(&mut self, command: &Command, now: f64) -> Begun {
        self.taken.retain(|_, entry| now - entry.sent <= COMMAND_LIFETIME_MS);
        if let Some(entry) = self.taken.get_mut(&command.id) {
            let lately = entry.answered.is_some_and(|answered| now - answered < AGAIN_AFTER_MS);
            if entry.outcome == Kept::Running || lately {
                return Begun::Busy;
            }
            if let (Kept::Reconcile, Some(noted)) = (&entry.outcome, &entry.prompt) {
                entry.answered = Some(now);
                return Begun::Reconcile(noted.clone());
            }
            entry.answered = Some(now);
            return match entry.outcome.result() {
                Some(result) if entry.lasting => Begun::Ended(result),
                _ => Begun::Read,
            };
        }
        let entry = Entry {
            sent: command.sent,
            lasting: lasting(&command.action),
            outcome: Kept::Running,
            answered: None,
            prompt: None,
        };
        self.taken.insert(command.id.clone(), entry);
        Begun::New
    }

    /// Notes what the thread of prompt `id` held before it goes (F17).
    pub(crate) fn note(&mut self, id: &str, noted: Noted) {
        if let Some(entry) = self.taken.get_mut(id) {
            entry.prompt = Some(noted);
        }
    }

    /// Command `id`, which was reconciled as not arrived, runs now.
    pub(crate) fn runs_again(&mut self, id: &str) {
        if let Some(entry) = self.taken.get_mut(id) {
            entry.outcome = Kept::Running;
        }
    }

    /// Records that command `id` ended with `result` at `now`; whether the file is to be written.
    pub(crate) fn end(&mut self, id: &str, result: &Result<(), Failed>, now: f64) -> bool {
        let Some(entry) = self.taken.get_mut(id) else {
            return false;
        };
        entry.outcome = Kept::of(result);
        entry.answered = Some(now);
        entry.lasting
    }

    /// Forgets command `id`, which did not run, so it may come again; whether the file is to be written.
    pub(crate) fn drop_it(&mut self, id: &str) -> bool {
        self.taken.remove(id).is_some_and(|entry| entry.lasting)
    }

    /// Whether command `id` was taken.
    pub(crate) fn taken(&self, id: &str) -> bool {
        self.taken.contains_key(id)
    }

    /// Keeps the lasting commands in `file` from now on, taking in those `read` from it whose lifetime did not end at
    /// `now`; the ids of those that ran when the app quit, which are unclear now and still owe their answer. A prompt
    /// among them whose thread was noted is reconciled against it once the iPhone asks again instead (F17).
    pub(crate) fn keep_in(&mut self, file: PathBuf, read: Vec<KeptEntry>, now: f64) -> Vec<String> {
        let mut owed = Vec::new();
        for kept in read.into_iter().filter(|kept| now - kept.sent <= COMMAND_LIFETIME_MS) {
            let outcome = match kept.outcome {
                Kept::Running if kept.prompt.is_some() => Kept::Reconcile,
                Kept::Running => {
                    owed.push(kept.id.clone());
                    Kept::Unclear(unknown().0)
                }
                outcome => outcome,
            };
            let entry = Entry {
                sent: kept.sent,
                lasting: true,
                outcome,
                answered: None,
                prompt: kept.prompt,
            };
            self.taken.entry(kept.id).or_insert(entry);
        }
        self.file = Some(file);
        owed
    }

    /// Forgets the file, as before the link knew its instance.
    #[cfg(test)]
    pub(crate) fn forget_file(&mut self) {
        self.file = None;
    }

    /// The file and what it is to hold now, once there is one.
    pub(crate) fn to_keep(&self) -> Option<(PathBuf, Vec<KeptEntry>)> {
        let file = self.file.clone()?;
        let kept = (self.taken.iter())
            .filter(|(_, entry)| entry.lasting)
            .map(|(id, entry)| KeptEntry {
                id: id.clone(),
                sent: entry.sent,
                outcome: entry.outcome.clone(),
                prompt: entry.prompt.clone(),
            })
            .collect();
        Some((file, kept))
    }
}

/// Why a command that ran when the app quit is unclear.
pub(crate) fn unknown() -> Explained {
    Explained(t("Ob der Befehl ausgeführt wurde, ist unklar.").to_owned())
}

/// The file that keeps the commands of the instance numbered `slot` in `dir`.
pub(crate) fn file_in(dir: &Path, slot: u32) -> PathBuf {
    dir.join(format!("commands-{slot}.json"))
}

/// The commands file `file` keeps; a damaged one is put aside and counts as empty.
pub(crate) fn read(file: &Path) -> Vec<KeptEntry> {
    let Ok(bytes) = std::fs::read(file) else {
        return Vec::new();
    };
    match serde_json::from_slice(&bytes) {
        Ok(kept) => kept,
        Err(error) => {
            ide_core::diag::report("the commands this Mac took were damaged", &error);
            if let Err(error) = std::fs::rename(file, file.with_extension("damaged.json")) {
                ide_core::diag::report("putting the damaged commands aside", &error);
            }
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests;
