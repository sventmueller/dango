//! The sessions a server runs by the agent's id of each, read once per connection off the main thread, which a tab
//! coming back joins instead of asking the server about every session it runs (E430).

use std::cell::RefCell;
use std::collections::HashMap;

use ide_server::Client;

type Waiting = Box<dyn FnOnce()>;

/// What the app knows of the sessions the connected server runs.
#[derive(Default)]
enum Known {
    /// Not read since the connection is new.
    #[default]
    Unread,
    /// Being read, with what waits for it.
    Reading(Vec<Waiting>),
    /// The server's ids by the agent's id of each session.
    Read(HashMap<String, u64>),
}

#[derive(Default)]
pub(super) struct Index(RefCell<Known>);

impl Index {
    /// The server's session the agent knows as `resume`, as read last.
    pub(super) fn find(&self, resume: &str) -> Option<u64> {
        match &*self.0.borrow() {
            Known::Read(sessions) => sessions.get(resume).copied(),
            _ => None,
        }
    }

    /// Runs `then` once the sessions are read; whether a read is to start, as none runs yet.
    pub(super) fn when_read(&self, then: Waiting) -> bool {
        let mut known = self.0.borrow_mut();
        match &mut *known {
            Known::Read(_) => {
                drop(known);
                then();
                false
            }
            Known::Reading(waiting) => {
                waiting.push(then);
                false
            }
            Known::Unread => {
                *known = Known::Reading(vec![then]);
                true
            }
        }
    }

    /// Takes in what the server runs and runs what waited for it.
    pub(super) fn read(&self, sessions: HashMap<String, u64>) {
        let before = std::mem::replace(&mut *self.0.borrow_mut(), Known::Read(sessions));
        if let Known::Reading(waiting) = before {
            for then in waiting {
                then();
            }
        }
    }

    /// Forgets what was read, as the connection is new; what waited runs, finding nothing.
    pub(super) fn reset(&self) {
        let before = std::mem::take(&mut *self.0.borrow_mut());
        if let Known::Reading(waiting) = before {
            for then in waiting {
                then();
            }
        }
    }
}

/// The sessions `client`'s server runs by the agent's id of each, in one call where the server can; blocks, so never
/// on the main thread.
pub(super) fn list(client: &Client) -> HashMap<String, u64> {
    let sessions = client.session_list(super::calls::READ).unwrap_or_default();
    (sessions.into_iter())
        .filter_map(|entry| Some((entry.resume?, entry.id)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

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
        index.read(HashMap::from([("agent-1".to_string(), 40)]));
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
    fn a_server_without_sessions_lists_none() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("index-none");
        assert!(list(&client).is_empty());
    }
}
