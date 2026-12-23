//! Who an agent tab is: its agent, its folder, its thread and the state that holds it, none of which changes while the
//! tab is open.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use ide_thread::ThreadId;
use splat_i18n::t;

use super::AgentTab;
use crate::State;
use crate::acp::Agent;

pub(crate) struct Identity {
    agent: Agent,
    cwd: PathBuf,
    thread: ThreadId,
    /// The state that holds the agent tabs.
    agents: Weak<State>,
    /// The tab itself, for what holds on to it without keeping it open, such as its overlay.
    me: OnceCell<Weak<AgentTab>>,
}

impl Identity {
    pub(super) fn new(agents: &Rc<State>, agent: Agent, cwd: PathBuf, thread: ThreadId) -> Identity {
        Identity {
            agent,
            cwd,
            thread,
            agents: Rc::downgrade(agents),
            me: OnceCell::new(),
        }
    }

    /// Learns the tab once it is shared; a tab stays the one it was first.
    pub(super) fn is_of(&self, tab: &Rc<AgentTab>) {
        let _ = self.me.set(Rc::downgrade(tab));
    }

    pub(crate) fn agent(&self) -> &Agent {
        &self.agent
    }

    pub(crate) fn cwd(&self) -> &Path {
        &self.cwd
    }

    pub(crate) fn thread(&self) -> &ThreadId {
        &self.thread
    }

    /// The state that holds the agent tabs, without keeping it.
    pub(crate) fn agents(&self) -> &Weak<State> {
        &self.agents
    }

    /// The tab, without keeping it open; none before it is shared.
    pub(crate) fn weak(&self) -> Weak<AgentTab> {
        self.me.get().cloned().unwrap_or_default()
    }

    /// What the session is called before anything names it.
    pub(super) fn untitled(&self) -> String {
        match &self.agent {
            Agent::Claude => t("Neue Sitzung").to_string(),
            other => other.name().to_string(),
        }
    }
}
