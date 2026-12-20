//! The form in which a [`Marked`] crosses to a copy of the thread in another process: the `thread` or the `patch`
//! beside what both carry.

use std::sync::Arc;

use ide_thread::{Change, Thread, ThreadPatch};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{Delta, Marked};
use crate::{Batch, FeedMark, Signal};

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
