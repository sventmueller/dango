//! The commands that act on the agent's session at once instead of opening an overlay (E203), such as `/compact` and
//! `/fork`. Only the routes whose table offers them reach these; what a route leaves out answers that this agent
//! cannot do it. What they need of the tab, such as sending a prompt, goes through [`ActionTab`].

use std::path::PathBuf;
use std::rc::Weak;

use ide_thread::{ThreadId, UserMessage};

use super::{Done, unavailable};
use crate::agents::Agent;
use crate::handle::{Handle, Inner};
use crate::history::Resume;

pub trait Actions {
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

    fn archive(&self, done: Done<()>) {
        done(Err(unavailable()));
    }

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
pub(super) struct NoActions;

impl Actions for NoActions {}

/// What the action commands need of the tab whose agent they act on; they call it on the main thread.
pub trait ActionTab {
    /// Sends `message` as the user's next prompt in the tab.
    fn dispatch(&self, message: UserMessage);

    /// Shows `text` as a notice of the tab's workspace.
    fn notice(&self, text: &str);
}

/// Where the action commands act.
pub struct ActionPlace {
    pub agent: Agent,
    /// The tab, while it is open.
    pub tab: Weak<dyn ActionTab>,
    /// The app's id of the tab's conversation.
    pub thread_id: ThreadId,
    pub cwd: PathBuf,
    /// Forgets the conversation `id` in the app's list once its stored thread is archived (`true`) or deleted; on
    /// the main thread.
    pub forget: fn(&ThreadId, bool),
    /// The open tab of the conversation `id`, for what an action that answered later tells and sends in it; on the
    /// main thread.
    pub reach: fn(&ThreadId) -> Option<std::rc::Rc<dyn ActionTab>>,
}

/// The action commands of the agent `place` names, through its running session `handle` where there is one: Codex's
/// also before its session started, so they can say why they wait.
pub fn actions(handle: Option<&Handle>, place: ActionPlace) -> Box<dyn Actions> {
    match handle.map(Handle::inner) {
        Some(Inner::OpenCode(session)) => Box::new(super::opencode_actions::OpenCodeActions::new(session.clone())),
        Some(Inner::Codex(session)) => Box::new(super::codex_actions::CodexActions::new(Some(session.clone()), place)),
        Some(Inner::Remote(remote)) if remote.kind.traits().actions.is_some() => {
            Box::new(super::remote_actions::RemoteActions::new(remote.clone(), place))
        }
        None if place.agent == Agent::Codex => Box::new(super::codex_actions::CodexActions::new(None, place)),
        Some(Inner::Claude(_) | Inner::Acp(_) | Inner::Remote(_)) | None => Box::new(NoActions),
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
