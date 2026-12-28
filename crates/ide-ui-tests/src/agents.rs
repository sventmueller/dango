//! What a panel keeps for the agents that run its tests.

use std::cell::RefCell;

use ide_ui_common::waiting::Waiting;

pub(crate) struct Agents<P> {
    pub(crate) waiting: Waiting<P>,
    /// The agent whose tests run, while they do.
    runs: RefCell<Option<String>>,
}

impl<P> Default for Agents<P> {
    fn default() -> Agents<P> {
        Agents {
            waiting: Waiting::default(),
            runs: RefCell::default(),
        }
    }
}

impl<P> Agents<P> {
    pub(crate) fn began(&self, agent: &str) {
        *self.runs.borrow_mut() = Some(agent.to_owned());
    }

    pub(crate) fn ended(&self) {
        self.runs.borrow_mut().take();
    }

    /// Whether the tests that run are those of `agent`.
    pub(crate) fn is_of(&self, agent: &str) -> bool {
        self.runs.borrow().as_deref() == Some(agent)
    }
}
