//! What a copy of the thread in another process takes of a batch, and the form in which it crosses there: the `thread`
//! or the `patch` beside what both carry.

use std::sync::Arc;

use ide_thread::{Change, Held, Thread, ThreadPatch};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{Batch, FeedMark, Signal};

/// A batch for a copy of the thread in another process: the whole batch after a clearing, else what its changes
/// touched.
#[derive(Debug, Clone)]
pub enum Delta {
    Whole(Batch),
    Patch {
        patch: Box<ThreadPatch>,
        changes: Vec<Change>,
        signals: Vec<Signal>,
    },
}

/// A [`Delta`] with where it stands in the session's feed, which [`crate::Mirror::lay`] checks.
#[derive(Debug, Clone)]
pub struct Marked {
    pub delta: Delta,
    pub mark: FeedMark,
}

impl Marked {
    /// Whether the agent's offer or settings may have changed with this batch: it says so, or a control event that may
    /// have said so was lost (C23).
    pub fn tells_offer(&self) -> bool {
        self.delta.tells_offer() || self.mark.lost_signals > 0
    }
}

impl Delta {
    /// Whether the agent says with this batch that its offer or settings changed.
    pub fn tells_offer(&self) -> bool {
        let signals = match self {
            Delta::Whole(batch) => &batch.signals,
            Delta::Patch { signals, .. } => signals,
        };
        (signals.iter()).any(|signal| matches!(signal, Signal::Ready | Signal::Capabilities))
    }

    /// `batch` for a copy that holds `held`, with only what came after in the texts that grew (E462).
    pub(crate) fn onto(batch: Batch, held: &mut Held) -> Delta {
        let patch = batch.thread.patch_onto(held, &batch.changes);
        Delta::with(batch, patch)
    }

    fn with(batch: Batch, patch: Option<ThreadPatch>) -> Delta {
        match patch {
            Some(patch) => Delta::Patch {
                patch: Box::new(patch),
                changes: batch.changes,
                signals: batch.signals,
            },
            None => Delta::Whole(batch),
        }
    }

    /// The batch again, laid onto `copy`, the thread as the subscriber's process knows it.
    pub fn into_batch(self, copy: &mut Thread) -> Batch {
        match self {
            Delta::Whole(batch) => {
                *copy = (*batch.thread).clone();
                batch
            }
            Delta::Patch {
                patch,
                changes,
                signals,
            } => {
                let laid = copy.apply_patch(*patch);
                Batch {
                    thread: Arc::new(copy.clone()),
                    changes: if laid { changes } else { vec![Change::Cleared] },
                    signals,
                }
            }
        }
    }
}

#[derive(Serialize)]
struct Told<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    thread: Option<&'a Thread>,
    #[serde(skip_serializing_if = "Option::is_none")]
    patch: Option<&'a ThreadPatch>,
    /// Only beside a patch, as a whole thread is drawn anew.
    #[serde(skip_serializing_if = "Option::is_none")]
    changes: Option<&'a [Change]>,
    signals: &'a [Signal],
    mark: &'a FeedMark,
}

#[derive(Deserialize)]
struct Heard {
    #[serde(default)]
    thread: Option<Arc<Thread>>,
    #[serde(default)]
    patch: Option<Box<ThreadPatch>>,
    #[serde(default, deserialize_with = "ide_thread::known_changes")]
    changes: Vec<Change>,
    #[serde(default, deserialize_with = "crate::feed::known_signals")]
    signals: Vec<Signal>,
    mark: FeedMark,
}

impl Serialize for Marked {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mark = &self.mark;
        match &self.delta {
            Delta::Whole(batch) => Told {
                thread: Some(&batch.thread),
                patch: None,
                changes: None,
                signals: &batch.signals,
                mark,
            },
            Delta::Patch {
                patch,
                changes,
                signals,
            } => Told {
                thread: None,
                patch: Some(patch),
                changes: Some(changes),
                signals,
                mark,
            },
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Marked {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Marked, D::Error> {
        let Heard {
            thread,
            patch,
            changes,
            signals,
            mark,
        } = Heard::deserialize(deserializer)?;
        let delta = match (thread, patch) {
            (Some(thread), _) => Delta::Whole(Batch {
                thread,
                changes: vec![Change::Cleared],
                signals,
            }),
            (None, Some(patch)) => Delta::Patch {
                patch,
                changes,
                signals,
            },
            (None, None) => return Err(D::Error::custom("a batch has neither `thread` nor `patch`")),
        };
        Ok(Marked { delta, mark })
    }
}
