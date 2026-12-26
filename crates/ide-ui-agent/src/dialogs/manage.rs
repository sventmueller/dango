//! The tab's side of the overlays' management, which `ide_session::manage` runs for every path (E146, E203): the
//! place it hands over, with the app's store of the MCP servers an ACP agent gets (`ChoicesHost::mcp_store`), and the
//! tab the action commands act through.

use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_core::explain::Explained;
use ide_session::manage::model::Scope;
use ide_session::manage::{ActionPlace, ActionTab, Place};
pub(crate) use ide_session::manage::{Actions, Done, Manage};
use ide_thread::{ThreadId, UserMessage};
use ide_ui_common::workspace_host::Notices;
use objc2::MainThreadMarker;

use crate::tab::AgentTab;
use crate::{Agent, State};

/// The agent of `tab`; `None` for the own agent, whose overlays are not built.
fn agent_of(tab: &AgentTab) -> Option<Agent> {
    (!tab.identity.agent().is_own()).then(|| tab.identity.agent().clone())
}

pub(crate) fn of(tab: &AgentTab) -> Box<dyn Manage> {
    let Some(agent) = agent_of(tab) else {
        return ide_session::manage::nothing();
    };
    let state = tab.state.borrow();
    let handle = state.source().handle();
    let place = Place {
        agent,
        cwd: tab.cwd().to_path_buf(),
        thread: state.thread().clone(),
        trusted: crate::tab_trust::trusted(tab),
        caps: state.acp_caps().cloned(),
        offer: state.source().offer(),
        environment: ide_ui_common::workspace_host::environment,
        mcp: crate::host::host().mcp_store(),
    };
    ide_session::manage::open(handle.as_ref(), place)
}

/// The commands of `tab`'s agent that its protocol offers a route for, run as actions on the session.
pub(crate) fn actions_of(tab: &AgentTab) -> Box<dyn Actions> {
    let Some(agent) = agent_of(tab) else {
        return ide_session::manage::actions(None, place_of(tab, Agent::Claude));
    };
    let handle = tab.state.borrow().source().handle();
    ide_session::manage::actions(handle.as_ref(), place_of(tab, agent))
}

/// Where the commands of `agent` act in `tab`; the own agent, which has none, passes Claude's.
fn place_of(tab: &AgentTab, agent: Agent) -> ActionPlace {
    let tab_handle: Weak<dyn ActionTab> = tab.identity.weak();
    let agents = tab.agents().map(|agents| agents.back(tab.mtm));
    let holding = agents.clone();
    ActionPlace {
        agent,
        tab: tab_handle,
        thread_id: tab.thread_id().clone(),
        cwd: tab.cwd().to_path_buf(),
        forget: Arc::new(move |id, archived| {
            if let Some(agents) = &agents {
                agents.with(|agents| forget(agents, id, archived));
            }
        }),
        reach: Arc::new(move |id| holding.as_ref()?.with(|agents| reach(agents, id)).flatten()),
    }
}

/// Forgets the conversation `id` in the Agents panel once its stored thread was archived or deleted.
fn forget(agents: &Rc<State>, id: &ThreadId, archived: bool) {
    if archived {
        crate::agent_panel::set_archived(agents, id, true);
    } else {
        crate::agent_panel::remove(agents, id);
    }
}

fn reach(agents: &State, id: &ThreadId) -> Option<Rc<dyn ActionTab>> {
    let tab = agents.tabs().into_iter().find(|tab| tab.thread_id() == id)?;
    Some(tab)
}

impl ActionTab for AgentTab {
    fn dispatch(&self, message: UserMessage) {
        crate::sending::dispatch(self, message);
    }

    fn notice(&self, text: &str) {
        if let Some(controller) = self.controller() {
            controller.show_notice(text);
        }
    }
}

/// Removes the allow rule `rule` Claude stored in `scope` of `project` through Claude's own writer, or straight from
/// the settings file where Claude Code is missing or too old for that writer; `done` runs on the main thread.
pub fn remove_claude_rule(
    mtm: MainThreadMarker,
    project: PathBuf,
    scope: Scope,
    rule: String,
    done: impl FnOnce(Result<(), Explained>) + 'static,
) {
    let bound = MainThreadBound::new(done, mtm);
    let back: Done<()> = Box::new(move |result| {
        ide_ui_common::util::main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                (bound.into_inner(mtm))(result);
            }
        });
    });
    ide_session::manage::remove_allow_rule(project, scope, rule, ide_ui_common::workspace_host::environment, back);
}
