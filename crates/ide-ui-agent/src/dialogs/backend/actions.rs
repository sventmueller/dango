//! The commands that act on the agent's session at once instead of opening an overlay (E203), such as `/compact` and
//! `/fork`. Only the routes whose table offers them reach these; what a route leaves out answers that this agent
//! cannot do it.

use super::{Done, unavailable};
use crate::source::Resume;
use crate::tab::AgentTab;

/// What an agent's action commands can do.
pub(crate) trait Actions {
    /// Compacts the conversation into a summary.
    fn compact(&self, done: Done<()>) {
        done(Err(unavailable()));
    }

    /// Branches the conversation off; the session to continue the branch in.
    fn fork(&self, done: Done<Resume>) {
        done(Err(unavailable()));
    }

    /// Names the session `name` in the agent's own store.
    fn rename(&self, _name: &str, done: Done<()>) {
        done(Err(unavailable()));
    }

    /// Archives the session.
    fn archive(&self, done: Done<()>) {
        done(Err(unavailable()));
    }

    /// Deletes the session.
    fn delete(&self, done: Done<()>) {
        done(Err(unavailable()));
    }

    /// Asks the agent to write the project's instruction file.
    fn init(&self, done: Done<()>) {
        done(Err(unavailable()));
    }

    /// Lets the agent plan before it changes anything, with `text` as the first request where there is one.
    fn plan(&self, _text: &str, done: Done<()>) {
        done(Err(unavailable()));
    }
}

/// An agent without action commands of its own.
struct NoActions;

impl Actions for NoActions {}

/// The action commands of `tab`'s agent.
pub(crate) fn of(tab: &AgentTab) -> Box<dyn Actions> {
    if let Some(session) = tab.state.borrow().source().opencode() {
        return Box::new(super::opencode_actions::OpenCodeActions::new(session));
    }
    match tab.route() {
        crate::dialogs::Route::Codex => Box::new(super::codex_actions::CodexActions::new(tab)),
        _ => Box::new(NoActions),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    /// Whether `call` answers at once that the agent cannot do it.
    fn refuses<T: 'static>(call: impl FnOnce(Done<T>)) -> bool {
        let (tx, rx) = channel();
        call(Box::new(move |result: Result<T, ide_core::explain::Explained>| {
            let _ = tx.send(result.err().map(|why| why.0));
        }));
        rx.try_recv() == Ok(Some(unavailable().0))
    }

    #[test]
    fn an_agent_without_actions_refuses_every_one_at_once() {
        let a = NoActions;
        assert!(refuses(|done| a.compact(done)));
        assert!(refuses(|done| a.fork(done)));
        assert!(refuses(|done| a.rename("name", done)));
        assert!(refuses(|done| a.archive(done)));
        assert!(refuses(|done| a.delete(done)));
        assert!(refuses(|done| a.init(done)));
        assert!(refuses(|done| a.plan("first", done)));
    }
}
