//! The commands that act on the agent's session at once instead of opening an overlay (E203), such as `/compact` and
//! `/fork`. Only the routes whose table offers them reach these; what a route leaves out answers that this agent
//! cannot do it. What they need of the tab, such as sending a prompt, goes through [`ActionTab`].

use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ide_thread::{ThreadId, UserMessage};

use super::{Done, unavailable};
use crate::agents::Agent;
use crate::handle::Handle;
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

pub(super) struct NoActions;

impl Actions for NoActions {}

/// What the action commands need of the tab whose agent they act on; they call it on the main thread.
pub trait ActionTab {
    /// Sends `message` as the user's next prompt in the tab.
    fn dispatch(&self, message: UserMessage);

    /// Shows `text` as a notice of the tab's workspace.
    fn notice(&self, text: &str);
}

/// Forgets a conversation in the app's list once its stored thread is archived (`true`) or deleted; on the main thread.
pub type Forget = Arc<dyn Fn(&ThreadId, bool) + Send + Sync>;

/// Finds the open tab of a conversation; on the main thread.
pub type Reach = Arc<dyn Fn(&ThreadId) -> Option<Rc<dyn ActionTab>> + Send + Sync>;

pub struct ActionPlace {
    pub agent: Agent,
    pub tab: Weak<dyn ActionTab>,
    /// The app's id of the tab's conversation.
    pub thread_id: ThreadId,
    pub cwd: PathBuf,
    pub forget: Forget,
    /// For what an action that answered later tells and sends in the tab.
    pub reach: Reach,
}

/// The action commands of the agent `place` names, through its running session `handle` where there is one: Codex's
/// also before its session started, so they can say why they wait.
pub fn actions(handle: Option<&Handle>, place: ActionPlace) -> Box<dyn Actions> {
    let Some(handle) = handle else {
        return match place.agent {
            Agent::Codex => Box::new(super::codex_actions::CodexActions::new(None, place)),
            _ => Box::new(NoActions),
        };
    };
    if let Some(session) = handle.local::<ide_opencode::Session>() {
        return Box::new(super::opencode_actions::OpenCodeActions::new(session.clone()));
    }
    if let Some(session) = handle.local::<ide_codex::Session>() {
        return Box::new(super::codex_actions::CodexActions::new(Some(session.clone()), place));
    }
    match handle.elsewhere() {
        Some(remote) if remote.kind.traits().actions.is_some() => {
            Box::new(super::remote_actions::RemoteActions::new(remote.clone(), place))
        }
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
