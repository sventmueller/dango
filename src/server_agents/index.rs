//! The sessions a server runs by the agent's id of each, read off the main thread for tabs that come back, which a tab
//! coming back joins instead of asking the server about every session it runs (E430).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use ide_server::{AskError, Client};
use ide_wire::SessionList;

type Waiting = Box<dyn FnOnce()>;

/// What the app knows of the sessions the connected server runs.
#[derive(Default)]
enum Known {
    /// Not read since the connection is new.
    #[default]
    Unread,
    /// Being read, with what waits for it.
    Reading(Vec<Waiting>),
    /// The server's ids by the agent's id of each session, at that revision of the list.
    Read(HashMap<String, u64>, u64),
}

#[derive(Default)]
pub(super) struct Index {
    known: RefCell<Known>,
    /// The revision the server last told of, which an older list no longer shows (E453).
    heard: Cell<u64>,
}

impl Index {
    /// The server's session the agent knows as `resume`, as read last.
    pub(super) fn find(&self, resume: &str) -> Option<u64> {
        match &*self.known.borrow() {
            Known::Read(sessions, _) => sessions.get(resume).copied(),
            _ => None,
        }
    }

    /// Runs `then` once the sessions are read; whether a read is to start, as none runs yet.
    pub(super) fn when_read(&self, then: Waiting) -> bool {
        let mut known = self.known.borrow_mut();
        match &mut *known {
            Known::Read(_, revision) if *revision >= self.heard.get() => {
                drop(known);
                then();
                false
            }
            Known::Reading(waiting) => {
                waiting.push(then);
                false
            }
            Known::Unread | Known::Read(..) => {
                *known = Known::Reading(vec![then]);
                true
            }
        }
    }

    /// The server told that its list is at `revision`.
    pub(super) fn heard(&self, revision: u64) {
        self.heard.set(self.heard.get().max(revision));
    }

    /// Takes in what the server runs, or that it did not say, and runs what waited for it.
    pub(super) fn read(&self, list: Option<SessionList>) {
        let known = list.map_or(Known::Unread, |list| {
            let sessions = (list.sessions.into_iter()).filter_map(|entry| Some((entry.resume?, entry.id)));
            Known::Read(sessions.collect(), list.revision)
        });
        self.put(known);
    }

    fn put(&self, known: Known) {
        let before = self.known.replace(known);
        if let Known::Reading(waiting) = before {
            for then in waiting {
                then();
            }
        }
    }

    /// Forgets what was read, as the connection is new; what waited runs, finding nothing.
    pub(super) fn reset(&self) {
        self.heard.set(0);
        self.put(Known::Unread);
    }
}

/// How often and with what pause a server too busy to list its sessions is asked again.
const ASKS: usize = 12;
const PAUSE: Duration = Duration::from_secs(1);

/// The sessions `client`'s server runs, `None` where it did not say; blocks, so never on the main thread.
pub(super) fn list(client: &Client) -> Option<SessionList> {
    asked(|| client.session_list(super::calls::READ), PAUSE)
}

/// What `ask` lists, asked again after `pause` while the server only has no time: a list taken for empty would start a
/// conversation a second time beside the session that runs it.
fn asked(ask: impl Fn() -> Result<SessionList, AskError>, pause: Duration) -> Option<SessionList> {
    for _ in 1..ASKS {
        match ask() {
            Err(AskError::Expired) => {}
            Err(AskError::Refused(why)) if why.passing => std::thread::sleep(pause),
            answered => return answered.ok(),
        }
    }
    ask()
        .inspect_err(|why| ide_core::diag::report("server", format!("the running sessions were not listed: {why:?}")))
        .ok()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use ide_wire::SessionEntry;

    use super::*;

    /// The list at `revision` with a session the agent knows as `agent-1`.
    fn listed(revision: u64) -> SessionList {
        let sessions = vec![SessionEntry {
            id: 40,
            resume: Some("agent-1".into()),
            title: None,
            parked: false,
        }];
        SessionList { revision, sessions }
    }

    #[test]
    fn what_asks_while_the_sessions_are_read_runs_once_they_are_and_later_at_once() {
        let index = Index::default();
        let ran = Rc::new(Cell::new(0));
        let count = || {
            let ran = Rc::clone(&ran);
            Box::new(move || ran.set(ran.get() + 1)) as Waiting
        };
        assert!(index.when_read(count()), "the first starts the read");
        assert!(!index.when_read(count()), "one read for all");
        assert_eq!(ran.get(), 0);
        index.read(Some(listed(1)));
        assert_eq!(ran.get(), 2);
        assert!(!index.when_read(count()));
        assert_eq!(ran.get(), 3);
        assert_eq!(index.find("agent-1"), Some(40));
        assert_eq!(index.find("agent-2"), None);
    }

    #[test]
    fn a_new_connection_reads_again_and_lets_nothing_wait_forever() {
        let index = Index::default();
        let ran = Rc::new(Cell::new(false));
        let seen = Rc::clone(&ran);
        index.when_read(Box::new(move || seen.set(true)));
        index.reset();
        assert!(ran.get());
        assert_eq!(index.find("agent-1"), None);
        assert!(index.when_read(Box::new(|| {})), "read again");
    }

    #[test]
    fn the_sessions_are_read_again_only_after_the_server_told_of_a_change() {
        let index = Index::default();
        index.when_read(Box::new(|| {}));
        index.heard(4);
        index.read(Some(listed(4)));
        assert!(!index.when_read(Box::new(|| {})), "the list already shows the change");
        index.heard(5);
        assert_eq!(index.find("agent-1"), Some(40));
        assert!(index.when_read(Box::new(|| {})), "a session may sleep since");
        index.read(Some(listed(6)));
        index.reset();
        index.when_read(Box::new(|| {}));
        index.read(Some(listed(1)));
        assert!(!index.when_read(Box::new(|| {})), "a server started again counts anew");
    }

    #[test]
    fn a_list_that_was_not_read_is_asked_for_again() {
        let index = Index::default();
        let ran = Rc::new(Cell::new(false));
        let seen = Rc::clone(&ran);
        index.when_read(Box::new(move || seen.set(true)));
        index.read(None);
        assert!(ran.get());
        assert!(index.when_read(Box::new(|| {})), "it is not known to be empty");
    }

    #[test]
    fn a_server_without_sessions_lists_none() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("index-none");
        assert!(list(&client).expect("a list").sessions.is_empty());
    }

    #[test]
    fn a_server_without_time_is_asked_for_its_sessions_again() {
        use ide_wire::{Refusal, refusal};

        let asks = Cell::new(0);
        let found = asked(
            || {
                asks.set(asks.get() + 1);
                match asks.get() {
                    1 => Err(AskError::Expired),
                    2 => Err(AskError::Refused(Refusal::of(refusal::BUSY))),
                    _ => Ok(listed(1)),
                }
            },
            Duration::ZERO,
        );
        assert_eq!((found, asks.get()), (Some(listed(1)), 3));

        let asks = Cell::new(0);
        let gone = asked(
            || {
                asks.set(asks.get() + 1);
                Err(AskError::Closed)
            },
            Duration::ZERO,
        );
        assert_eq!((gone, asks.get()), (None, 1), "a new connection reads them again");
    }
}
