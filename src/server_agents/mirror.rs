//! What the app keeps of each session a server runs for the tabs, so a tab reads it without asking across (E430):
//! the flags, the offer and settings, the thread and what each tab's feed holds, filled by reads off the main thread
//! that one news of the session starts and further news only repeats once it is done.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use ide_session::{Batch, Delta, Marked, Offer, SessionId, SessionState, Signal, SubscriberId};
use ide_thread::{Capabilities, Change, Thread, ThreadId};
use ide_ui_agent::Link;

/// The copy of the thread a feed's batches lay onto: with the feed's revisions, so a lost batch shows as a gap
/// (E427), or, from a server older than the app, without (R158).
pub(super) enum Copy {
    Marked(ide_session::Mirror),
    Plain(Thread),
}

/// What a read took from a feed for its copy.
pub(super) enum Taken {
    Marked(Box<Marked>),
    Plain(Delta),
}

impl Taken {
    /// Whether the feed dropped signals before this batch, as more piled up than it keeps (C23).
    pub(super) fn lost(&self) -> bool {
        matches!(self, Taken::Marked(marked) if marked.mark.lost_signals > 0)
    }

    fn signals(&self) -> &[Signal] {
        let delta = match self {
            Taken::Marked(marked) => &marked.delta,
            Taken::Plain(delta) => delta,
        };
        match delta {
            Delta::Whole(batch) => &batch.signals,
            Delta::Patch { signals, .. } => signals,
        }
    }
}

impl Copy {
    /// Lays `taken` onto the copy; the gap where the copy missed a batch before it.
    fn lay(&mut self, taken: Taken) -> Result<Batch, ide_session::Gap> {
        match (self, taken) {
            (Copy::Marked(copy), Taken::Marked(marked)) => copy.lay(*marked),
            (Copy::Plain(copy), Taken::Plain(delta)) => Ok(delta.into_batch(copy)),
            (copy, Taken::Marked(marked)) => {
                *copy = Copy::Marked(ide_session::Mirror::default());
                copy.lay(Taken::Marked(marked))
            }
            (copy, Taken::Plain(delta)) => {
                let mut plain = blank();
                let batch = delta.into_batch(&mut plain);
                *copy = Copy::Plain(plain);
                Ok(batch)
            }
        }
    }
}

/// One tab's feed of the session: its subscriber as the tab knows it, the one in the server now, which a new
/// connection changes (E426), the key it subscribes under, so asking again adds no second subscriber (E428), the
/// copy of the thread the server's batches lay onto, and what waits for the tab.
struct Feed {
    tab: SubscriberId,
    there: SubscriberId,
    key: String,
    copy: Copy,
    waiting: Option<Batch>,
}

/// The session as the app knows it.
#[derive(Default)]
pub(super) struct Mirror {
    pub(super) state: Option<SessionState>,
    pub(super) offer: Option<Offer>,
    pub(super) settings: Option<Capabilities>,
    pub(super) thread: Option<Arc<Thread>>,
    pub(super) link: Link,
    /// What the session's handle read last (`handle`).
    pub(super) kept: Arc<std::sync::Mutex<super::handle::Kept>>,
    /// The own agent's policy as the session's last reply to a command for it said (E430).
    pub(super) policy: Option<ide_session::Reply>,
    /// Whether the policy is being asked for.
    pub(super) policy_asking: bool,
    /// A subscription made with the start, which the tab that started the session claims.
    prepared: Option<(SubscriberId, ide_session::PathKind)>,
    feeds: Vec<Feed>,
    reading: bool,
    again: bool,
}

/// What one read of the session found, off the main thread.
#[derive(Default)]
pub(super) struct Read {
    /// Each feed's news by the tab's subscriber; `None` for a subscriber the server no longer knows.
    pub(super) feeds: Vec<(SubscriberId, Option<Taken>)>,
    /// The feeds whose take got no answer, which may have drained the feed there (F19).
    pub(super) failed: Vec<SubscriberId>,
    pub(super) state: Option<SessionState>,
    /// The offer and settings, read again when the agent said they changed.
    pub(super) learned: Option<(Option<Offer>, Option<Capabilities>)>,
}

/// What a read's end asks for next.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Next {
    /// News came while the read ran.
    pub(super) again: bool,
    /// A feed the server no longer knows, so the session is to be joined again.
    pub(super) unknown: bool,
    /// The feeds that missed a batch, or whose take got no answer, to take the whole thread (E427, F19).
    pub(super) gaps: Vec<SubscriberId>,
    /// A feed dropped signals, so what they said, such as that a prompt went out, is asked for (C23).
    pub(super) lost: bool,
}

/// A feed opened in the server: its subscriber there, the key it subscribed under, its copy and first batch.
pub(crate) struct Opened {
    pub(super) there: SubscriberId,
    pub(super) key: String,
    pub(super) copy: Copy,
    pub(super) first: Batch,
}

/// The session found again after the connection was new, with a whole snapshot for each feed (E425, E426).
pub(super) struct Rejoined {
    pub(super) feeds: Vec<(SubscriberId, Opened)>,
    pub(super) state: Option<SessionState>,
    pub(super) offer: Option<Offer>,
    pub(super) settings: Option<Capabilities>,
}

/// Whether `taken` says the agent's offer or settings changed.
pub(super) fn learns(taken: &Taken) -> bool {
    (taken.signals().iter()).any(|signal| matches!(signal, Signal::Ready | Signal::Capabilities))
}

/// `earlier` and `later` as one batch for a tab that takes in both at once.
fn joined(earlier: Option<Batch>, later: Batch) -> Batch {
    let Some(mut earlier) = earlier else {
        return later;
    };
    if later.is_redraw() {
        earlier.changes = later.changes;
    } else if !earlier.is_redraw() {
        earlier.changes.extend(later.changes);
    }
    earlier.signals.extend(later.signals);
    earlier.thread = later.thread;
    earlier
}

impl Mirror {
    /// The session just started or joined: its first subscription with its snapshot, which the tab that started it
    /// claims.
    pub(super) fn prepared(
        opened: Opened,
        kind: ide_session::PathKind,
        learned: (Option<Offer>, Option<Capabilities>),
        state: Option<SessionState>,
    ) -> Mirror {
        let subscriber = opened.there;
        let mut mirror = Mirror {
            state,
            offer: learned.0,
            settings: learned.1,
            thread: Some(Arc::clone(&opened.first.thread)),
            prepared: Some((subscriber, kind)),
            ..Mirror::default()
        };
        mirror.feeds.push(Feed {
            tab: subscriber,
            there: subscriber,
            key: opened.key,
            copy: opened.copy,
            waiting: Some(opened.first),
        });
        mirror
    }

    /// Takes in `opened`, a feed opened for another tab; the subscriber that tab knows it by, the one there unless a
    /// feed of an earlier connection holds that.
    pub(super) fn add_feed(&mut self, opened: Opened) -> SubscriberId {
        let taken = |id: SubscriberId| self.feeds.iter().any(|feed| feed.tab == id);
        let mut tab = opened.there;
        for _ in 0..=self.feeds.len() {
            if !taken(tab) {
                break;
            }
            tab = next_subscriber(tab);
        }
        self.thread = Some(Arc::clone(&opened.first.thread));
        self.feeds.push(Feed {
            tab,
            there: opened.there,
            key: opened.key,
            copy: opened.copy,
            waiting: Some(opened.first),
        });
        tab
    }

    /// Hands the subscription made with the start to the tab that asks first.
    pub(super) fn claim(&mut self) -> Option<(SubscriberId, ide_session::PathKind)> {
        self.prepared.take()
    }

    /// The flags as the tab reads them: a session out of reach takes no prompts, so they wait in the tab.
    pub(super) fn flags(&self) -> Option<SessionState> {
        let mut state = self.state?;
        if !self.link.reaches() {
            state.takes_prompts = false;
        }
        Some(state)
    }

    /// The agent's id of the session, by which a server that restarted finds it again.
    pub(super) fn resume(&self) -> Option<String> {
        self.thread
            .as_ref()
            .and_then(|thread| thread.session().map(str::to_owned))
    }

    /// What waits for the tab of `subscriber`; an empty batch while nothing does, `None` for a feed not kept here.
    pub(super) fn take(&mut self, subscriber: SubscriberId) -> Option<Batch> {
        let thread = self.thread.clone();
        let feed = self.feeds.iter_mut().find(|feed| feed.tab == subscriber)?;
        feed.waiting.take().or_else(|| {
            thread.map(|thread| Batch {
                thread,
                changes: Vec::new(),
                signals: Vec::new(),
            })
        })
    }

    /// Lets the tab's feed of `subscriber` go; its subscriber in the server, to end there.
    pub(super) fn leave(&mut self, subscriber: SubscriberId) -> Option<SubscriberId> {
        let at = self.feeds.iter().position(|feed| feed.tab == subscriber)?;
        Some(self.feeds.remove(at).there)
    }

    /// The feeds as the server knows them, by the tab's subscriber, for a read.
    pub(super) fn feeds(&self) -> Vec<(SubscriberId, SubscriberId)> {
        self.feeds.iter().map(|feed| (feed.tab, feed.there)).collect()
    }

    /// The feeds with the keys they subscribe under, by the tab's subscriber, to subscribe again.
    pub(super) fn keys(&self) -> Vec<(SubscriberId, String)> {
        self.feeds.iter().map(|feed| (feed.tab, feed.key.clone())).collect()
    }

    /// Whether a read is to start now; one under way only notes that another is due after it.
    pub(super) fn begin_read(&mut self) -> bool {
        if self.reading {
            self.again = true;
            return false;
        }
        self.reading = true;
        true
    }

    /// Takes in `read`; what is to be read next: again as news came while it ran, the session anew where the server
    /// no longer knows a feed, and the whole thread for a feed that missed a batch, whose control events are kept.
    pub(super) fn end_read(&mut self, read: Read) -> Next {
        self.reading = false;
        let mut next = Next {
            again: std::mem::take(&mut self.again),
            ..Next::default()
        };
        if let Some(state) = read.state {
            self.state = Some(state);
        }
        if let Some((offer, settings)) = read.learned {
            self.offer = offer;
            self.settings = settings;
            super::handle::Kept::forget_reads(&self.kept);
        }
        next.gaps = (read.failed.into_iter())
            .filter(|tab| self.feeds.iter().any(|feed| feed.tab == *tab))
            .collect();
        for (tab, taken) in read.feeds {
            let Some(feed) = self.feeds.iter_mut().find(|feed| feed.tab == tab) else {
                continue;
            };
            let Some(taken) = taken else {
                next.unknown = true;
                continue;
            };
            next.lost |= taken.lost();
            match feed.copy.lay(taken) {
                Ok(batch) => {
                    self.thread = Some(Arc::clone(&batch.thread));
                    feed.waiting = Some(joined(feed.waiting.take(), batch));
                }
                Err(gap) => {
                    if let Some(waiting) = &mut feed.waiting {
                        waiting.signals.extend(gap.signals);
                    } else if let Some(thread) = self.thread.clone() {
                        feed.waiting = Some(Batch {
                            thread,
                            changes: Vec::new(),
                            signals: gap.signals,
                        });
                    }
                    next.gaps.push(tab);
                }
            }
        }
        next
    }

    /// Takes in the session found again on a new connection: each feed's subscriber there and a whole snapshot in
    /// place of what waited (E426).
    pub(super) fn rejoined(&mut self, rejoined: Rejoined, older: bool) {
        self.state = rejoined.state.or(self.state);
        self.offer = rejoined.offer;
        self.settings = rejoined.settings;
        self.link = if older { Link::Older } else { Link::Here };
        for (tab, opened) in rejoined.feeds {
            let Some(feed) = self.feeds.iter_mut().find(|feed| feed.tab == tab) else {
                continue;
            };
            feed.there = opened.there;
            feed.key = opened.key;
            feed.copy = opened.copy;
            self.thread = Some(Arc::clone(&opened.first.thread));
            let signals = feed.waiting.take().map(|batch| batch.signals).unwrap_or_default();
            feed.waiting = Some(Batch {
                thread: opened.first.thread,
                changes: vec![Change::Cleared],
                signals: signals.into_iter().chain(opened.first.signals).collect(),
            });
        }
    }

    /// The session is gone from the server: it shows as ended, with what the tab had.
    pub(super) fn missing(&mut self) {
        self.link = Link::Missing;
        if let Some(state) = &mut self.state {
            state.ended = true;
            state.takes_prompts = false;
        }
    }
}

/// The mirrors of the servers' sessions by the app's id.
#[derive(Default)]
pub(super) struct Mirrors(RefCell<HashMap<SessionId, Mirror>>);

impl Mirrors {
    pub(super) fn insert(&self, session: SessionId, mirror: Mirror) {
        self.0.borrow_mut().insert(session, mirror);
    }

    pub(super) fn remove(&self, session: SessionId) -> Option<Mirror> {
        self.0.borrow_mut().remove(&session)
    }

    /// What `f` gives of the mirror of `session`, while there is one.
    pub(super) fn with<R>(&self, session: SessionId, f: impl FnOnce(&mut Mirror) -> R) -> Option<R> {
        self.0.borrow_mut().get_mut(&session).map(f)
    }

    /// The sessions kept here that `of` says belong to a connection.
    pub(super) fn sessions(&self, of: impl Fn(SessionId) -> bool) -> Vec<SessionId> {
        let all: Vec<SessionId> = self.0.borrow().keys().copied().collect();
        all.into_iter().filter(|session| of(*session)).collect()
    }
}

/// The subscriber after `id`, for a tab whose feed's number there an earlier feed holds.
fn next_subscriber(id: SubscriberId) -> SubscriberId {
    let next = serde_json::to_value(id)
        .ok()
        .and_then(|value| value.as_u64())
        .map(|number| number.wrapping_add(1));
    next.and_then(|number| serde_json::from_value(serde_json::Value::from(number)).ok())
        .unwrap_or(id)
}

/// A thread for a copy that has not had its snapshot yet.
pub(super) fn blank() -> Thread {
    Thread::new(ThreadId::new(), "", "")
}

#[cfg(test)]
mod tests;
