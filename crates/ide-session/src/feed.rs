//! The fan-out to the views and the orchestrator that follow a session (C71): each has a feed of its own, the
//! control events complete and in order, the invalidations coalesced, and a redraw from the snapshot when they pile
//! up. A view that comes later starts with the snapshot. Each batch is marked with the feed's generation and revision
//! (E427), so a copy in another process sees a batch it missed.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use ide_agent_core::FailureKind;
use ide_core::explain::Explained;
use ide_core::json::{As, Keep, Outcome};
use ide_thread::{Change, Held, Thread};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::id::{SubscriberId, TurnId};
use crate::inbox::Coalesced;
use crate::rule::{RequestKind, Verdict};
use crate::turn::TurnEnd;

mod marked;

pub use marked::{Delta, Marked};

/// A control event of a session, which every subscriber gets in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    /// The session is open and takes prompts.
    Ready,
    /// What the agent offers changed: models, modes, its account.
    Capabilities,
    /// A prompt went out, and its turn runs.
    TurnStarted(TurnId),
    TurnEnded(TurnEnd),
    /// A request waits for the user, as the rule left it to them; for an order, it waits with a red dot.
    Waiting {
        /// The agent's id of the request.
        request: String,
        kind: RequestKind,
    },
    /// The rule answered a request.
    Decided {
        /// The agent's id of the request.
        request: String,
        verdict: Verdict,
    },
    /// Handing an answer to the agent failed, in the path's words.
    AnswerFailed {
        /// The agent's id of the request.
        request: String,
        message: String,
    },
    /// The path's event stream broke off; the thread may lag behind the agent until it is reconciled.
    StreamGap,
    /// Messages, waiting requests and usage were read from the agent again after a gap.
    Resynced,
    /// Reconciling after a gap failed; the thread may lag behind the agent until `Driver::resync` succeeds.
    NeedsPause(String),
    /// A prompt that waited went out, after its checkpoint where one is taken, or the path refused it.
    Delivered {
        turn: TurnId,
        /// The agent's id of the message where the path gives one, which rewinding names; or the path's words
        /// when it refused the prompt.
        #[serde(with = "As::<Outcome<Keep<Option<String>>, Keep<Explained>>>")]
        sent: Result<Option<String>, Explained>,
        #[cfg(feature = "checkpoints")]
        #[serde(default, deserialize_with = "ide_core::unknown::readable_or_default")]
        checkpoint: Option<ide_git::Checkpoint>,
    },
    /// The checkpoint before a turn's prompt, or its end, could not be recorded.
    #[cfg(feature = "checkpoints")]
    CheckpointFailed {
        turn: TurnId,
        message: String,
    },
    /// The end of a turn is recorded in the checkpoint taken before it.
    #[cfg(feature = "checkpoints")]
    CheckpointFinished {
        turn: TurnId,
        /// The commit of the checkpoint before the turn.
        started: ide_git::CommitId,
        /// The checkpoint with the end recorded, which restoring takes.
        finished: ide_git::Checkpoint,
    },
    /// The user stored a rule of the own agent for the project, for the app to keep.
    #[cfg(feature = "own-agent")]
    RuleAdded(ide_agent::Rule),
    /// The path reports a failure, such as a missing sign-in.
    Failed {
        /// Its words for the user.
        message: String,
        /// What it means for the one who started the session.
        kind: FailureKind,
    },
    /// Remote Control changed: Claude's connection or that of Codex's shared server.
    RemoteControl,
    /// A sign-in the app started ended (Codex): to the agent's account, or to an MCP server.
    SignIn {
        /// The MCP server; `None` for the agent's account.
        server: Option<String>,
        /// Whether it succeeded, or why not where the agent says.
        #[serde(with = "As::<Outcome<Keep<()>, Keep<Option<String>>>>")]
        outcome: Result<(), Option<String>>,
    },
    Ended {
        /// The end of its error output.
        stderr: String,
    },
}

/// What a subscriber gets: the thread as it is, the invalidations since its last batch and the control events in
/// order. `[Change::Cleared]` means redraw everything from `thread`, as the first batch and one after a backlog do.
#[derive(Debug, Clone)]
pub struct Batch {
    /// The thread as of the driver's last flush, shared with the driver and the other subscribers.
    pub thread: Arc<Thread>,
    /// What changed since the subscriber's last batch; a whole thread in another process is always drawn anew.
    pub changes: Vec<Change>,
    /// The control events since then.
    pub signals: Vec<Signal>,
}

impl Batch {
    /// Whether the subscriber redraws from the snapshot instead of applying single changes.
    pub fn is_redraw(&self) -> bool {
        self.changes.contains(&Change::Cleared)
    }
}

/// Reads control events another process sent, leaving out those this version cannot read.
pub(crate) fn known_signals<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Signal>, D::Error> {
    let signals = Vec::<Value>::deserialize(deserializer)?;
    Ok((signals.into_iter())
        .filter_map(|signal| match Signal::deserialize(&signal) {
            Ok(signal) => Some(signal),
            Err(_) => {
                // serde's error may quote the signal, so only its name is told.
                ide_core::diag::report("reading a session's signal", signal_name(&signal));
                None
            }
        })
        .collect())
}

/// The name of the variant `signal` was written from.
fn signal_name(signal: &Value) -> &str {
    signal
        .as_str()
        .or_else(|| signal.as_object()?.keys().next().map(String::as_str))
        .unwrap_or("without a name")
}

/// Where a batch stands in its session's feed: a copy at revision `base` of the same generation takes it and is at
/// `revision` then; one at another revision missed a batch and takes the whole thread instead.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedMark {
    /// Changes with every start of the session's driver, also when a released session starts again.
    pub generation: u64,
    /// The revision the subscriber's previous batch brought it to.
    pub base: u64,
    /// The revision this batch brings it to.
    pub revision: u64,
    /// How many control events the feed dropped since the previous batch, as more piled up than it keeps.
    pub lost_signals: u64,
}

/// How many control events a feed keeps for a subscriber that does not take them; past it, the oldest go and the next
/// batch redraws from the snapshot.
pub(crate) const MAX_SIGNALS: usize = 1024;

/// How many failures of its start a session keeps for subscribers that come later.
const STANDING: usize = 8;

struct Feed {
    changes: Coalesced,
    signals: Vec<Signal>,
    /// The revision the last batch brought the subscriber to.
    seen: u64,
    /// The control events dropped since the last batch.
    lost: u64,
    /// What the subscriber's copy holds of the texts that still grow, where it takes additions.
    held: Held,
}

impl Feed {
    fn new(seen: u64) -> Feed {
        Feed {
            changes: Coalesced::cleared(),
            signals: Vec::new(),
            seen,
            lost: 0,
            held: Held::default(),
        }
    }

    fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.signals.is_empty()
    }

    fn push(&mut self, signal: &Signal) {
        if *signal == Signal::Capabilities && self.signals.last() == Some(signal) {
            return;
        }
        if self.signals.len() >= MAX_SIGNALS {
            self.signals.remove(0);
            self.lost += 1;
            self.changes.add([Change::Cleared]);
        }
        self.signals.push(signal.clone());
    }
}

#[derive(Default)]
pub(crate) struct Feeds {
    next: u64,
    feeds: BTreeMap<SubscriberId, Feed>,
    /// The subscribers taken under a key of their own, which taking one again under it finds.
    keys: HashMap<String, SubscriberId>,
    /// The control events that say where the session stands, which every new subscriber takes first: a session on a
    /// server may be ready, have failed to start or have ended before the app's feed opens there.
    standing: Vec<Signal>,
    generation: u64,
    /// Rises with every publication that brought something.
    revision: u64,
}

impl Feeds {
    pub(crate) fn new(generation: u64) -> Feeds {
        Feeds {
            generation,
            ..Feeds::default()
        }
    }

    /// A new subscriber, whose first batch is the snapshot.
    pub(crate) fn subscribe(&mut self) -> SubscriberId {
        self.next += 1;
        let id = SubscriberId(self.next);
        let mut feed = Feed::new(self.revision);
        feed.signals.clone_from(&self.standing);
        self.feeds.insert(id, feed);
        id
    }

    /// The subscriber taken under `key`, made now unless it is there; a repeated one starts again from the snapshot,
    /// as its caller may have missed what it took before.
    pub(crate) fn subscribe_as(&mut self, key: &str) -> SubscriberId {
        if let Some(id) = self.keys.get(key).copied()
            && let Some(feed) = self.feeds.get_mut(&id)
        {
            feed.changes.add([Change::Cleared]);
            return id;
        }
        let id = self.subscribe();
        self.keys.insert(key.to_owned(), id);
        id
    }

    pub(crate) fn unsubscribe(&mut self, id: SubscriberId) -> bool {
        self.keys.retain(|_, keyed| *keyed != id);
        self.feeds.remove(&id).is_some()
    }

    pub(crate) fn len(&self) -> usize {
        self.feeds.len()
    }

    /// Hands `changes` and `signals` to every feed; the subscribers whose feed was empty until now, which the app
    /// tells that a batch waits.
    pub(crate) fn publish(&mut self, changes: &[Change], signals: &[Signal]) -> Vec<SubscriberId> {
        let mut woken = Vec::new();
        if !changes.is_empty() || !signals.is_empty() {
            self.revision += 1;
        }
        for signal in signals {
            self.stand(signal);
        }
        for (id, feed) in &mut self.feeds {
            let was_empty = feed.is_empty();
            feed.changes.add(changes.iter().cloned());
            for signal in signals {
                feed.push(signal);
            }
            if was_empty && !feed.is_empty() {
                woken.push(*id);
            }
        }
        woken
    }

    fn stand(&mut self, signal: &Signal) {
        let ready = self.standing.contains(&Signal::Ready);
        let keeps = match signal {
            Signal::Ready | Signal::Capabilities => !self.standing.contains(signal),
            Signal::Failed { kind, .. } => {
                (!ready || matches!(kind, FailureKind::SignIn(_))) && self.standing.len() < STANDING
            }
            Signal::Ended { .. } => true,
            _ => false,
        };
        if keeps {
            self.standing.push(signal.clone());
        }
    }

    /// What waits for `id`, emptied; `None` for a subscriber that is not there.
    pub(crate) fn take(&mut self, id: SubscriberId, thread: &Arc<Thread>) -> Option<Batch> {
        self.take_marked(id, thread).map(|(batch, _)| batch)
    }

    /// What waits for `id`, emptied, with where it stands; `None` for a subscriber that is not there.
    pub(crate) fn take_marked(&mut self, id: SubscriberId, thread: &Arc<Thread>) -> Option<(Batch, FeedMark)> {
        let feed = self.feeds.get_mut(&id)?;
        feed.held = Held::default();
        let mark = FeedMark {
            generation: self.generation,
            base: std::mem::replace(&mut feed.seen, self.revision),
            revision: self.revision,
            lost_signals: std::mem::take(&mut feed.lost),
        };
        let batch = Batch {
            thread: Arc::clone(thread),
            changes: feed.changes.take(),
            signals: std::mem::take(&mut feed.signals),
        };
        Some((batch, mark))
    }

    /// What waits for `id`, emptied, for a copy that takes additions to the texts it holds, or everything where it
    /// takes the `whole` thread; `None` for a subscriber that is not there.
    pub(crate) fn take_grown(&mut self, id: SubscriberId, whole: bool, thread: &Arc<Thread>) -> Option<Marked> {
        let feed = self.feeds.get_mut(&id)?;
        if whole {
            feed.changes.add([Change::Cleared]);
        }
        let mut held = std::mem::take(&mut feed.held);
        let (batch, mark) = self.take_marked(id, thread)?;
        let delta = Delta::onto(batch, &mut held);
        self.feeds.get_mut(&id)?.held = held;
        Some(Marked { delta, mark })
    }
}

#[cfg(test)]
mod tests {
    use ide_thread::ThreadId;

    use super::*;

    #[test]
    fn a_late_subscriber_starts_with_a_redraw_and_each_feed_keeps_its_own_backlog() {
        let thread = Arc::new(Thread::new(ThreadId::from("t"), "x", "/w"));
        let mut feeds = Feeds::default();
        let early = feeds.subscribe();
        assert!(feeds.take(early, &thread).unwrap().is_redraw());
        assert_eq!(feeds.publish(&[Change::Usage], &[Signal::Ready]), [early]);
        let late = feeds.subscribe();
        assert!(feeds.publish(&[Change::Todos], &[Signal::Capabilities]).is_empty());
        let first = feeds.take(early, &thread).unwrap();
        assert!(!first.is_redraw());
        assert_eq!(first.signals, [Signal::Ready, Signal::Capabilities]);
        let joined = feeds.take(late, &thread).unwrap();
        assert!(joined.is_redraw());
        assert!(
            Arc::ptr_eq(&first.thread, &joined.thread),
            "batches share the snapshot instead of copying it"
        );
        assert_eq!(
            joined.signals,
            [Signal::Ready, Signal::Capabilities],
            "it hears that the session is ready"
        );
        assert!(feeds.unsubscribe(late));
        assert!(feeds.take(late, &thread).is_none());
        assert_eq!(feeds.len(), 1);
    }

    #[test]
    fn a_late_subscriber_hears_where_the_session_stands() {
        let thread = Arc::new(Thread::new(ThreadId::from("t"), "x", "/w"));
        let mut feeds = Feeds::default();
        let keeper = feeds.subscribe();
        feeds.publish(&[Change::Usage], &[Signal::Ready, Signal::Capabilities]);
        feeds.publish(&[], &[Signal::Capabilities, Signal::RemoteControl]);
        let late = feeds.subscribe();
        let batch = feeds.take(late, &thread).unwrap();
        assert!(batch.is_redraw());
        assert_eq!(batch.signals, [Signal::Ready, Signal::Capabilities]);
        let ended = Signal::Ended { stderr: "gone".into() };
        feeds.publish(&[], std::slice::from_ref(&ended));
        let last = feeds.subscribe();
        assert_eq!(feeds.take(last, &thread).unwrap().signals.last(), Some(&ended));
        assert_eq!(
            feeds.take(keeper, &thread).unwrap().signals.len(),
            4,
            "the first heard each as it came"
        );
    }

    #[test]
    fn each_batch_says_the_revision_it_starts_from_and_brings_the_subscriber_to() {
        let thread = Arc::new(Thread::new(ThreadId::from("t"), "x", "/w"));
        let mut feeds = Feeds::new(7);
        let one = feeds.subscribe();
        let (first, mark) = feeds.take_marked(one, &thread).unwrap();
        assert!(first.is_redraw());
        assert_eq!((mark.generation, mark.base, mark.revision), (7, 0, 0));
        feeds.publish(&[Change::Usage], &[]);
        feeds.publish(&[], &[]);
        feeds.publish(&[Change::Todos], &[Signal::Ready]);
        let (_, mark) = feeds.take_marked(one, &thread).unwrap();
        assert_eq!((mark.base, mark.revision), (0, 2), "an empty publication moves nothing");
        let (_, mark) = feeds.take_marked(one, &thread).unwrap();
        assert_eq!((mark.base, mark.revision), (2, 2));
        feeds.publish(&[Change::Usage], &[Signal::Capabilities]);
        let Marked { delta, mark } = feeds.take_grown(one, true, &thread).unwrap();
        let Delta::Whole(whole) = delta else {
            panic!("a copy that missed a batch takes everything");
        };
        assert_eq!(whole.signals, [Signal::Capabilities]);
        assert_eq!((mark.base, mark.revision), (2, 3));
        assert!(feeds.take_grown(SubscriberId(99), true, &thread).is_none());
    }

    #[test]
    fn a_key_finds_its_subscriber_again_and_restarts_it_from_the_snapshot() {
        let thread = Arc::new(Thread::new(ThreadId::from("t"), "x", "/w"));
        let mut feeds = Feeds::default();
        let first = feeds.subscribe_as("tab-1");
        assert!(feeds.take(first, &thread).unwrap().is_redraw());
        feeds.publish(&[Change::Usage], &[]);
        assert_eq!(
            feeds.subscribe_as("tab-1"),
            first,
            "a lost answer leaves no second subscriber"
        );
        assert_eq!(feeds.len(), 1);
        assert!(feeds.take(first, &thread).unwrap().is_redraw());
        assert_ne!(feeds.subscribe_as("tab-2"), first);
        assert!(feeds.unsubscribe(first));
        let again = feeds.subscribe_as("tab-1");
        assert_ne!(again, first, "an ended subscriber is not handed out again");
    }

    #[test]
    fn a_feed_nobody_takes_keeps_a_bounded_number_of_signals_and_then_redraws() {
        let thread = Arc::new(Thread::new(ThreadId::from("t"), "x", "/w"));
        let mut feeds = Feeds::default();
        let idle = feeds.subscribe();
        let _ = feeds.take(idle, &thread);
        for _ in 0..MAX_SIGNALS + 5 {
            feeds.publish(&[], &[Signal::StreamGap]);
        }
        let (batch, mark) = feeds.take_marked(idle, &thread).unwrap();
        assert_eq!(batch.signals.len(), MAX_SIGNALS);
        assert_eq!(mark.lost_signals, 5);
        assert!(
            batch.is_redraw(),
            "what the lost signals said is read from the snapshot"
        );
        let (_, mark) = feeds.take_marked(idle, &thread).unwrap();
        assert_eq!(mark.lost_signals, 0);
    }
}
