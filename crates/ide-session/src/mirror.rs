//! A session's thread as a client in another process keeps it (E427): it takes a batch only on top of the revision it
//! came from, so a batch lost on the way shows as a gap, which the whole thread then closes.

use std::sync::Arc;

use ide_thread::{Change, Thread, ThreadId};

use crate::{Batch, Delta, Marked, Signal};

/// The copy of a session's thread with the generation and revision of the feed it stands at.
pub struct Mirror {
    thread: Thread,
    /// The feed's generation and revision the copy stands at; `None` before the first whole thread.
    at: Option<(u64, u64)>,
}

impl Default for Mirror {
    fn default() -> Mirror {
        Mirror {
            thread: Thread::new(ThreadId::new(), "", ""),
            at: None,
        }
    }
}

/// A batch the copy could not take, as it missed one before it or cannot read what changed: the client takes the whole
/// thread ([`crate::FeedAsk::whole`]); the batch's control events are handed back, as they happened nonetheless.
#[derive(Debug, Clone)]
pub struct Gap {
    pub signals: Vec<Signal>,
}

impl Mirror {
    pub fn thread(&self) -> &Thread {
        &self.thread
    }

    /// The feed's generation and revision the copy stands at, `None` before it took a whole thread.
    pub fn at(&self) -> Option<(u64, u64)> {
        self.at
    }

    /// Lays `marked` onto the copy and gives the batch as the subscriber reads it, or the gap when the copy does not
    /// stand where the batch starts or the batch tells of a change this version does not know.
    pub fn lay(&mut self, marked: Marked) -> Result<Batch, Gap> {
        let Marked { delta, mark } = marked;
        let at = Some((mark.generation, mark.revision));
        match delta {
            Delta::Whole(batch) => {
                self.thread = (*batch.thread).clone();
                self.at = at;
                Ok(batch)
            }
            Delta::Patch { changes, signals, .. }
                if self.at != Some((mark.generation, mark.base)) || changes.contains(&Change::Cleared) =>
            {
                Err(Gap { signals })
            }
            Delta::Patch {
                patch,
                changes,
                signals,
            } => {
                if !self.thread.apply_patch(*patch) {
                    return Err(Gap { signals });
                }
                self.at = at;
                Ok(Batch {
                    thread: Arc::new(self.thread.clone()),
                    changes,
                    signals,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::{AgentMessage, EntryKind, Lane, Update};

    use super::*;
    use crate::FeedMark;

    fn mark(generation: u64, base: u64, revision: u64) -> FeedMark {
        FeedMark {
            generation,
            base,
            revision,
            lost_signals: 0,
        }
    }

    fn put(thread: &mut Thread, key: &str) -> Vec<Change> {
        thread.apply(Update::Put {
            lane: Lane::Main,
            key: Some(key.into()),
            at: std::time::SystemTime::now(),
            entry: EntryKind::AgentMessage(AgentMessage {
                markdown: key.into(),
                streaming: false,
            }),
        })
    }

    fn patch(thread: &Thread, changes: Vec<Change>, mark: FeedMark) -> Marked {
        Marked {
            delta: Delta::Patch {
                patch: Box::new(thread.patch(&changes).expect("a patch")),
                changes,
                signals: vec![Signal::Ready],
            },
            mark,
        }
    }

    #[test]
    fn a_batch_hands_on_the_entries_it_left_alone_as_they_are() {
        let mut server = Thread::new(ThreadId::from("t"), "claude", "/w");
        put(&mut server, "a1");
        put(&mut server, "a2");
        let mut mirror = Mirror::default();
        let whole = Batch {
            thread: Arc::new(server.clone()),
            changes: vec![Change::Cleared],
            signals: Vec::new(),
        };
        let marked = Marked {
            delta: Delta::Whole(whole),
            mark: mark(5, 0, 1),
        };
        let before = mirror.lay(marked).unwrap().thread;
        let changes = server.apply(Update::Append {
            key: "a2".into(),
            text: " more".into(),
        });
        let after = mirror.lay(patch(&server, changes, mark(5, 1, 2))).unwrap().thread;
        let (before, after) = (before.entries(&Lane::Main), after.entries(&Lane::Main));
        assert!(Arc::ptr_eq(&before[0], &after[0]));
        assert!(!Arc::ptr_eq(&before[1], &after[1]));
        assert_eq!(after[1], server.entries(&Lane::Main)[1]);
    }

    #[test]
    fn a_copy_takes_batches_in_order_and_reports_one_it_missed() {
        let mut server = Thread::new(ThreadId::from("t"), "claude", "/w");
        let mut mirror = Mirror::default();
        let whole = Marked {
            delta: Delta::Whole(Batch {
                thread: Arc::new(server.clone()),
                changes: vec![Change::Cleared],
                signals: Vec::new(),
            }),
            mark: mark(5, 0, 1),
        };
        let early = patch(&server, Vec::new(), mark(5, 0, 0));
        assert!(mirror.lay(early).is_err(), "nothing is laid before the whole thread");
        mirror.lay(whole).unwrap();
        assert_eq!(mirror.at(), Some((5, 1)));

        let changes = put(&mut server, "a1");
        mirror.lay(patch(&server, changes, mark(5, 1, 2))).unwrap();
        assert!(mirror.thread().entry_by_key("a1").is_some());

        let _lost = put(&mut server, "a2");
        let changes = put(&mut server, "a3");
        let gap = mirror.lay(patch(&server, changes, mark(5, 3, 4))).unwrap_err();
        assert_eq!(gap.signals, [Signal::Ready], "the signals are not lost with the gap");
        assert_eq!(mirror.at(), Some((5, 2)), "the copy stays where it was");

        let restarted = put(&mut server, "a4");
        assert!(
            mirror.lay(patch(&server, restarted, mark(6, 2, 3))).is_err(),
            "a batch of a later start of the session is no continuation"
        );
    }
}
