//! What a debugger keeps for the agents that use it: which sessions they started, and what they wait for.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ide_ui_common::waiting::Waiting;

/// Where the start an agent asked for stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Begun {
    Pending,
    Came(u64),
    Failed(String),
}

struct Last {
    number: u64,
    agent: String,
    stands: Begun,
}

pub(crate) struct Agents<P> {
    pub(crate) waiting: Waiting<P>,
    /// The next start is an agent's.
    due: Cell<bool>,
    count: Cell<u64>,
    /// The last start, if an agent asked for it.
    last: RefCell<Option<Last>>,
    /// The agent of each session one started.
    owners: RefCell<BTreeMap<u64, String>>,
    /// How often each session stopped.
    stops: RefCell<BTreeMap<u64, u64>>,
}

impl<P> Default for Agents<P> {
    fn default() -> Agents<P> {
        Agents {
            waiting: Waiting::default(),
            due: Cell::default(),
            count: Cell::default(),
            last: RefCell::default(),
            owners: RefCell::default(),
            stops: RefCell::default(),
        }
    }
}

impl<P> Agents<P> {
    /// `agent` starts a session next; the number of that start.
    pub(crate) fn expect(&self, agent: &str) -> u64 {
        let number = self.count.get() + 1;
        self.count.set(number);
        self.due.set(true);
        *self.last.borrow_mut() = Some(Last {
            number,
            agent: agent.to_owned(),
            stands: Begun::Pending,
        });
        number
    }

    /// A session is being started, by the user unless an agent was expected.
    pub(crate) fn launches(&self) {
        if !self.due.replace(false) {
            self.last.borrow_mut().take();
        }
    }

    /// Has a start that was expected and did not begin count as failed, so that the next one counts as the user's.
    pub(crate) fn settle_start(&self) {
        if self.due.replace(false) {
            self.failed("The debugger could not start it now.");
        }
    }

    /// The agent whose start is under way.
    pub(crate) fn starter(&self) -> Option<String> {
        let last = self.last.borrow();
        (last.as_ref())
            .filter(|last| last.stands == Begun::Pending)
            .map(|last| last.agent.clone())
    }

    /// The session being started has the number `id`.
    pub(crate) fn came(&self, id: u64) {
        if let Some(last) = (self.last.borrow_mut().as_mut()).filter(|last| last.stands == Begun::Pending) {
            last.stands = Begun::Came(id);
            self.owners.borrow_mut().insert(id, last.agent.clone());
        }
    }

    pub(crate) fn failed(&self, why: &str) {
        if let Some(last) = (self.last.borrow_mut().as_mut()).filter(|last| last.stands == Begun::Pending) {
            last.stands = Begun::Failed(why.to_owned());
        }
    }

    /// Where the start `number` stands; `None` once another took its place.
    pub(crate) fn begun(&self, number: u64) -> Option<Begun> {
        let last = self.last.borrow();
        (last.as_ref())
            .filter(|last| last.number == number)
            .map(|last| last.stands.clone())
    }

    /// The agent that started the session `id`; `None` for one of the user's.
    pub(crate) fn owner(&self, id: u64) -> Option<String> {
        self.owners.borrow().get(&id).cloned()
    }

    pub(crate) fn stopped(&self, id: u64) {
        *self.stops.borrow_mut().entry(id).or_default() += 1;
    }

    pub(crate) fn stops(&self, id: u64) -> u64 {
        self.stops.borrow().get(&id).copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_belongs_to_whoever_asked_for_its_start() {
        let agents = Agents::<()>::default();
        let first = agents.expect("a");
        agents.launches();
        assert_eq!(agents.begun(first), Some(Begun::Pending));
        assert_eq!(agents.starter().as_deref(), Some("a"));
        agents.came(4);
        agents.came(5);
        assert_eq!(agents.begun(first), Some(Begun::Came(4)));
        assert_eq!(
            (agents.owner(4).as_deref(), agents.owner(5), agents.starter()),
            (Some("a"), None, None)
        );
        agents.launches();
        agents.came(6);
        assert_eq!((agents.owner(6), agents.begun(first)), (None, None));
    }

    #[test]
    fn a_start_that_failed_keeps_why_until_the_next() {
        let agents = Agents::<()>::default();
        let start = agents.expect("a");
        agents.launches();
        agents.failed("no adapter");
        agents.came(1);
        assert_eq!(agents.begun(start), Some(Begun::Failed("no adapter".into())));
        assert_eq!(agents.owner(1), None);
    }

    #[test]
    fn a_start_that_never_began_leaves_the_next_to_the_user() {
        let agents = Agents::<()>::default();
        let start = agents.expect("a");
        agents.settle_start();
        assert!(matches!(agents.begun(start), Some(Begun::Failed(_))));
        agents.launches();
        agents.came(2);
        assert_eq!((agents.begun(start), agents.owner(2)), (None, None));
    }

    #[test]
    fn stops_are_counted_for_each_session() {
        let agents = Agents::<()>::default();
        agents.stopped(1);
        agents.stopped(1);
        assert_eq!((agents.stops(1), agents.stops(2)), (2, 0));
    }
}
