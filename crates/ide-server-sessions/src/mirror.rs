//! What the app keeps of each session a server runs for the tabs, so a tab reads it without asking across (E430):
//! the flags, the offer and settings, the thread and what each tab's feed holds, filled by reads off the main thread
//! that one news of the session starts and further news only repeats once it is done.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use ide_agent_host::reach::{Link, Unreached};
use ide_session::{Batch, Marked, Offer, SessionId, SessionState, SubscriberId};
use ide_thread::{Capabilities, Change, Thread};

use super::kept::Kept;
use super::reads::{Found, Reads};
use super::rejoins::{Follows, Rejoins};

/// One tab's feed of the session: its subscriber as the tab knows it, the one in the server now, which a new
/// connection changes (E426), the key it opens under, so asking again adds no second subscriber (E428), the
/// copy of the thread the server's batches lay onto, and what waits for the tab.
struct Feed {
    tab: SubscriberId,
    there: SubscriberId,
    key: String,
    copy: ide_session::Mirror,
    waiting: Option<Batch>,
}

impl Feed {
    /// The generation the number in the server comes from (E473), which the first batch told.
    fn generation(&self) -> u64 {
        self.copy.at().map_or(0, |(generation, _)| generation)
    }
}

/// The session as the app knows it.
#[derive(Default)]
pub(super) struct Mirror {
    pub(super) state: Option<SessionState>,
    pub(super) offer: Option<Offer>,
    pub(super) settings: Option<Capabilities>,
    pub(super) thread: Option<Arc<Thread>>,
    pub(super) link: Link,
    /// When the session is joined again (E456).
    pub(super) rejoins: Rejoins,
    /// Whether a tab on the session is on screen, which decides whose whole thread comes first.
    pub(super) front: ide_server_client::Front,
    /// What the session's handle read last (`handle`).
    pub(super) kept: Arc<std::sync::Mutex<Kept>>,
    /// The own agent's policy as the session's last reply to a command for it said (E430).
    pub(super) policy: Option<ide_session::Reply>,
    /// Whether the policy is being asked for.
    pub(super) policy_asking: bool,
    /// A subscription made with the start, which the tab that started the session claims.
    prepared: Option<(SubscriberId, ide_session::PathKind)>,
    feeds: Vec<Feed>,
    /// When the feeds are read (E471).
    reads: Reads,
}

/// A feed as a read asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Asked {
    /// The subscriber as the tab knows it.
    pub(super) tab: SubscriberId,
    /// The one in the server now.
    pub(super) there: SubscriberId,
    /// The generation the number there comes from (E473).
    pub(super) generation: u64,
    /// Whether it takes the whole thread, as it missed a batch (E427).
    pub(super) whole: bool,
}

/// What one read of the session found, off the main thread.
#[derive(Default)]
pub(super) struct Read {
    /// Each feed's news by the tab's subscriber; `None` for a subscriber the server no longer knows.
    pub(super) feeds: Vec<(SubscriberId, Option<Box<Marked>>)>,
    /// The feeds whose take got no answer, which may have drained the feed there (F19).
    pub(super) failed: Vec<SubscriberId>,
    pub(super) state: Option<SessionState>,
    /// The offer and settings, read again when the agent said they changed.
    pub(super) learned: Option<(Option<Offer>, Option<Capabilities>)>,
}

/// What a read's end asks for next.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Next {
    /// A feed the server no longer knows, so the session is to be joined again in place of what follows.
    pub(super) unknown: bool,
    /// A feed dropped signals, so what they said, such as that a prompt went out, is asked for (C23).
    pub(super) lost: bool,
    /// The read after this one.
    pub(super) follows: Follows,
}

/// A feed opened in the server: its subscriber there, the key it opened under, its copy and first batch.
pub struct Opened {
    pub(super) there: SubscriberId,
    pub(super) key: String,
    pub(super) copy: ide_session::Mirror,
    pub(super) first: Batch,
}

/// The agent's offer and settings with the session's flags, as a worker read them.
pub type Learned = ((Option<Offer>, Option<Capabilities>), SessionState);

/// A feed opened on a session there, the path the session takes, what its agent offers and its flags.
pub type Opening = (Opened, ide_session::PathKind, Learned);

/// What the app knows of a session it joins again: the agent's id, and each feed's key by the tab's subscriber.
pub(super) struct Before {
    pub(super) resume: Option<String>,
    pub(super) keys: Vec<(SubscriberId, String)>,
    /// Whether the session is on screen, as it is while the rejoin waits for its turn.
    pub(super) front: ide_server_client::Front,
}

/// The session found again after the connection was new, with a whole snapshot for each feed (E425, E426).
pub(super) struct Rejoined {
    pub(super) feeds: Vec<(SubscriberId, Opened)>,
    pub(super) state: SessionState,
    /// The offer and settings; `None` where no feed was there to open, which tells them.
    pub(super) offered: Option<(Option<Offer>, Option<Capabilities>)>,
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
    pub(super) fn prepared(opened: Opened, kind: ide_session::PathKind, ((offer, settings), state): Learned) -> Mirror {
        let subscriber = opened.there;
        let mut mirror = Mirror {
            state: Some(state),
            offer,
            settings,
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

    /// Takes in `opened`, a feed opened for another tab, with what opening it learned; the subscriber that tab knows it
    /// by, the one there unless a feed of an earlier connection holds that.
    pub(super) fn add_feed(&mut self, opened: Opened, ((offer, settings), state): Learned) -> SubscriberId {
        (self.offer, self.settings, self.state) = (offer, settings, Some(state));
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

    /// Lets the tab's feed of `subscriber` go; its subscriber in the server with the generation the number comes
    /// from, to end there.
    pub(super) fn leave(&mut self, subscriber: SubscriberId) -> Option<(SubscriberId, u64)> {
        let at = self.feeds.iter().position(|feed| feed.tab == subscriber)?;
        let feed = self.feeds.remove(at);
        Some((feed.there, feed.generation()))
    }

    /// Whether no tab has a feed of the session and no change of its handle is still to be asked after.
    pub(super) fn is_unfollowed(&self) -> bool {
        self.feeds.is_empty() && !self.holds_unclear()
    }

    /// Starts joining the session again, which its tabs show: what is known of it; `None` where a rejoin runs, after
    /// which another follows (E456).
    pub(super) fn begin_rejoin(&mut self) -> Option<Before> {
        if !self.rejoins.begin() {
            return None;
        }
        self.link = Link::Reconnecting;
        Some(Before {
            resume: self.resume(),
            keys: self.feeds.iter().map(|feed| (feed.tab, feed.key.clone())).collect(),
            front: Arc::clone(&self.front),
        })
    }

    /// The rejoin under way failed for `why` while its connection holds or not: the session shows as missing where the
    /// server runs it no more, else as out of reach (E425, E426); what follows.
    pub(super) fn not_rejoined(&mut self, why: Unreached, connected: bool) -> Follows {
        use super::rejoins::Went;
        match why {
            Unreached::Gone => self.missing(),
            Unreached::Mismatch => self.reads.unreadable(),
            _ => self.link = Link::Lost,
        }
        self.rejoins.end(match why {
            Unreached::Gone | Unreached::Mismatch => Went::Final,
            _ => Went::Failed { connected },
        })
    }

    /// Whether the rejoin planned after round `round` goes out now: none took its place, and neither the connection
    /// went nor the session came back meanwhile, which has its own rejoin or needs none.
    pub(super) fn rejoin_due(&self, round: u64) -> bool {
        self.link == Link::Lost && self.rejoins.is_due(round)
    }

    /// Whether a change the session's handle made is still to be asked after there (E424).
    pub(super) fn holds_unclear(&self) -> bool {
        Kept::holds_unclear(&self.kept)
    }

    /// The feeds a read that starts now asks for; `None` where none is to start ([`Reads::begin`]).
    pub(super) fn begin_read(&mut self) -> Option<Vec<Asked>> {
        let whole = self.reads.begin()?;
        let asked = (self.feeds.iter()).map(|feed| Asked {
            tab: feed.tab,
            there: feed.there,
            generation: feed.generation(),
            whole: whole.contains(&feed.tab),
        });
        Some(asked.collect())
    }

    /// Whether the read planned after round `round` goes out now: nothing overtook its pause, and no rejoin is due,
    /// which brings whole snapshots itself.
    pub(super) fn read_due(&mut self, round: u64) -> bool {
        let joins = matches!(self.link, Link::Missing | Link::Lost | Link::Reconnecting);
        !joins && self.reads.pause_over(round)
    }

    /// Takes in what a read `found` while its connection holds or not; what is to be read next: again as news came
    /// while it ran, the session anew where the server no longer knows a feed, and the whole thread for a feed that
    /// missed a batch, whose control events are kept.
    pub(super) fn end_read(&mut self, found: Result<Read, Unreached>, connected: bool) -> Next {
        let mut next = Next {
            unknown: false,
            lost: false,
            follows: Follows::Nothing,
        };
        let read = match found {
            Ok(read) => read,
            Err(why) => {
                for feed in &self.feeds {
                    self.reads.owe(feed.tab);
                }
                next.follows = self.reads.end(match why {
                    Unreached::Mismatch => Found::Unreadable,
                    _ => Found::Failed { connected },
                });
                return next;
            }
        };
        if let Some(state) = read.state {
            self.state = Some(state);
        }
        if let Some((offer, settings)) = read.learned {
            self.offer = offer;
            self.settings = settings;
            Kept::forget_reads(&self.kept);
        }
        let mut went = Found::Everything;
        for tab in read.failed {
            if self.feeds.iter().any(|feed| feed.tab == tab) {
                self.reads.owe(tab);
                went = Found::Failed { connected };
            }
        }
        for (tab, taken) in read.feeds {
            let Some(taken) = taken else {
                next.unknown |= self.feeds.iter().any(|feed| feed.tab == tab);
                continue;
            };
            next.lost |= taken.mark.lost_signals > 0;
            if self.lay(tab, *taken) {
                continue;
            }
            let new = self.reads.owe(tab);
            went = match went {
                Found::Everything if new => Found::Gap,
                Found::Gap if new => Found::Gap,
                _ => Found::Failed { connected },
            };
        }
        next.follows = self.reads.end(went);
        next
    }

    /// Lays `taken` onto the copy of the tab's feed `tab`, for the tab to take; false where the copy missed a batch
    /// before it.
    fn lay(&mut self, tab: SubscriberId, taken: Marked) -> bool {
        let Some(feed) = self.feeds.iter_mut().find(|feed| feed.tab == tab) else {
            return true;
        };
        let gap = match feed.copy.lay(taken) {
            Ok(batch) => {
                self.thread = Some(Arc::clone(&batch.thread));
                feed.waiting = Some(joined(feed.waiting.take(), batch));
                return true;
            }
            Err(gap) => gap,
        };
        if let Some(waiting) = &mut feed.waiting {
            waiting.signals.extend(gap.signals);
        } else if let Some(thread) = self.thread.clone() {
            feed.waiting = Some(Batch {
                thread,
                changes: Vec::new(),
                signals: gap.signals,
            });
        }
        false
    }

    /// Takes in the session found again on a new connection: each feed's subscriber there and a whole snapshot in
    /// place of what waited (E426).
    pub(super) fn rejoined(&mut self, rejoined: Rejoined) {
        self.state = Some(rejoined.state);
        if let Some((offer, settings)) = rejoined.offered {
            (self.offer, self.settings) = (offer, settings);
        }
        self.link = Link::Here;
        self.reads.joined();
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

#[cfg(test)]
mod tests;
