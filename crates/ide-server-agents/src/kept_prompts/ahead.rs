//! The writes of kept prompts that the agents' thread does not wait for: a new prompt is written before its call goes
//! on ([`Ahead`]), and that one which waited goes to its agent now is noted while the other sessions run
//! ([`Noting`]).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use ide_core::LockRepairing;
use ide_session::Prompt;

use super::delivery::{Delivery, OnDisk};
use super::disk::{Left, name_of, store};
use super::{Handed, Head, Kept, Place, Waiting, weight};

/// What has a session flushed, by its number, once its prompt is noted.
pub type Noted = Arc<dyn Fn(u64) + Send + Sync>;

/// A prompt whose files are written before the server answers for it; they go again unless [`Kept::adopt`] takes it.
pub struct Ahead {
    dir: PathBuf,
    waiting: Waiting,
}

impl Ahead {
    /// Has the prompt on the disk; one the disk does not take is written again, and refused, as its call goes on.
    pub fn write(&mut self) {
        let written = catch_unwind(AssertUnwindSafe(|| store(Some(&self.dir), &mut self.waiting)));
        if written.is_err() {
            self.waiting.disk = OnDisk::Missing;
        }
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        if self.waiting.disk.has_file()
            && let Err(error) = Left::of(&self.waiting).remove(&self.dir)
        {
            ide_core::diag::report("server", format!("a prompt that did not go stays on the disk: {error}"));
        }
    }
}

/// That a prompt goes to its agent, on its way to the disk.
#[derive(Debug, Clone)]
pub(super) struct Noting {
    handed: Handed,
    outcome: Arc<Outcome>,
}

#[derive(Debug, Default)]
struct Outcome {
    stored: Mutex<Option<bool>>,
    known: Condvar,
}

impl Outcome {
    /// Set once in a single step, so a panic leaves nothing to repair.
    fn lock(&self) -> MutexGuard<'_, Option<bool>> {
        self.stored.lock_repairing("the note of a prompt", |_| {})
    }
}

impl Noting {
    pub(super) fn is_under_way(&self) -> bool {
        self.outcome.lock().is_none()
    }

    /// Whether the disk took it, once that is known.
    fn stored(&self) -> bool {
        let mut stored = self.outcome.lock();
        loop {
            if let Some(stored) = *stored {
                return stored;
            }
            stored = match self.outcome.known.wait(stored) {
                Ok(stored) => stored,
                Err(poisoned) => {
                    drop(poisoned.into_inner());
                    self.outcome.lock()
                }
            };
        }
    }
}

impl Waiting {
    /// Takes in what became of a note under way, waiting for it: only then may its files be written or removed.
    pub(super) fn settle(&mut self) {
        let Some(noting) = self.noting.take() else { return };
        if noting.stored() {
            self.disk.wrote();
            self.ahead = None;
            self.head.handed = Some(noting.handed);
        } else {
            self.disk.failed();
        }
    }

    /// Notes in `dir` that it goes as `handed` says, on a thread of its own, and then tells `noted` of `session`.
    pub(super) fn note(&mut self, dir: &Path, handed: Handed, session: u64, noted: Noted) {
        let outcome = Arc::new(Outcome::default());
        let mut copy = self.clone();
        copy.head.handed = Some(handed.clone());
        self.noting = Some(Noting {
            handed,
            outcome: Arc::clone(&outcome),
        });
        let dir = dir.to_path_buf();
        ide_core::thread::detach_or_run("server-prompt", move || {
            let stored = catch_unwind(AssertUnwindSafe(|| store(Some(&dir), &mut copy))).unwrap_or(false);
            *outcome.lock() = Some(stored);
            outcome.known.notify_all();
            noted(session);
        });
    }
}

impl Kept {
    /// What to write before the prompt of call `key` to `place` goes on in session `session`, noted as handed over
    /// where it goes `at_once`; `None` where nothing is kept on the disk or the call is not to be taken as it stands.
    pub fn ahead(
        &mut self,
        key: &str,
        place: Place,
        prompt: &Prompt,
        (session, at_once): (u64, bool),
    ) -> Option<Ahead> {
        let dir = self.dir.clone().filter(|_| !self.blind && !self.holds(key))?;
        self.next += 1;
        let head = Head {
            handed: at_once.then(|| self.handed_now(session)),
            ..Head::new(key, self.next, place, prompt)
        };
        let waiting = Waiting {
            file: name_of(&head),
            head,
            bytes: weight(prompt),
            delivery: Delivery::new(None, None),
            disk: OnDisk::Nothing,
            ahead: None,
            noting: None,
            stray: false,
        };
        Some(Ahead { dir, waiting })
    }

    /// Takes the files of `ahead` for the prompt of its call, just added, where they hold what it is now.
    pub fn adopt(&mut self, mut ahead: Ahead) {
        let theirs = &mut ahead.waiting;
        let Some(waiting) = (self.waiting.iter_mut()).find(|waiting| waiting.head.key == theirs.head.key) else {
            return;
        };
        if theirs.disk != OnDisk::Current || !waiting.head.is_same(&theirs.head) {
            return;
        }
        waiting.disk = std::mem::replace(&mut theirs.disk, OnDisk::Nothing);
        waiting.head.order = theirs.head.order;
        waiting.file = std::mem::take(&mut theirs.file);
        waiting.ahead = theirs.head.handed.take();
    }

    /// Has notes of prompts on their way to their agents go on without the caller from now on, which `noted` tells of
    /// each; with `None` they are on the disk before [`Kept::hand`] returns.
    pub fn put_off(&mut self, noted: Option<Noted>) {
        self.noted = noted;
    }
}
