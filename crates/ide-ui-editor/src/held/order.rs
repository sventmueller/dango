//! The order of the writes and removals of each copy: every request takes a turn, and a job on the copies' lane acts
//! only while its turn is the latest of its copy, so a job that waited, or ran beside another, never removes a newer
//! copy nor brings back one that was removed meanwhile.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

use ide_core::LockIgnoringPoison;
use ide_document::Snapshot;
use ide_document::recovery::{Recovery, RecoveryId};

/// What a copy holds besides its text and base: the title of an untitled document and the folder of its window.
pub(crate) struct Content {
    pub(crate) snapshot: Snapshot,
    pub(crate) title: Option<String>,
    pub(crate) project: Option<PathBuf>,
}

/// What a job does with a copy.
pub(crate) enum Act {
    Store(Content),
    Discard,
}

/// The latest turn of every copy that has one.
#[derive(Default)]
pub(crate) struct Order {
    pub(crate) latest: Mutex<Turns>,
    /// Held while a job acts, so that two jobs of the lane never act on a copy at once.
    pub(crate) acting: Mutex<()>,
}

#[derive(Default)]
pub(crate) struct Turns {
    pub(crate) next: u64,
    pub(crate) of: HashMap<RecoveryId, u64>,
}

impl Order {
    /// The next turn of the copy `id`, which every turn taken before gives way to.
    pub(crate) fn claim(&self, id: &RecoveryId) -> u64 {
        let mut turns = self.latest.lock_ignoring_poison();
        turns.next += 1;
        let turn = turns.next;
        turns.of.insert(id.clone(), turn);
        turn
    }

    pub(crate) fn is_latest(&self, id: &RecoveryId, turn: u64) -> bool {
        self.latest.lock_ignoring_poison().of.get(id) == Some(&turn)
    }

    /// Does `act` to the copy `id` in `place` if `turn` is still its latest; whether it did. A removal that ran ends
    /// the record of the copy, so that no older write finds a turn to act on.
    pub(crate) fn run(&self, place: &Recovery, id: &RecoveryId, turn: u64, act: &Act) -> io::Result<bool> {
        let _acting = self.acting.lock_ignoring_poison();
        if !self.is_latest(id, turn) {
            return Ok(false);
        }
        match act {
            Act::Store(content) => place.store(
                id,
                &content.snapshot,
                content.title.as_deref(),
                content.project.as_deref(),
            )?,
            Act::Discard => {
                place.discard(id)?;
                let mut turns = self.latest.lock_ignoring_poison();
                if turns.of.get(id) == Some(&turn) {
                    turns.of.remove(id);
                }
            }
        }
        Ok(true)
    }
}
