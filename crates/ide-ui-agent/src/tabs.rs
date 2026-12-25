//! The open agent tabs of the running app, and which of them work.

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::workspace_host::AsWorkspace;

use crate::{AgentKey, AgentTab, driven, host, tab};

pub(crate) fn get(key: AgentKey) -> Option<Rc<AgentTab>> {
    host::state().tab(key)
}

pub fn all() -> Vec<Rc<AgentTab>> {
    host::state().tabs()
}

pub fn of_workspace(controller: &(impl AsWorkspace + ?Sized)) -> Vec<Rc<AgentTab>> {
    host::state().tabs_of(&controller.as_workspace())
}

/// Whether an open agent tab works in `folder`.
pub fn working_in(folder: &Path) -> bool {
    host::state().tabs().iter().any(|tab| tab.cwd() == folder)
}

/// Whether `tab` works or holds prompts back that may still go out: queued, handed to its session or unclear.
pub fn holds_prompts(tab: &AgentTab) -> bool {
    let state = tab.state.borrow();
    state.running()
        || !state.queue().is_empty()
        || !state.handed_turns().is_empty()
        || !state.outbox_unclear_list().is_empty()
}

/// The agent tabs of the workspace that work now, by title: a turn, a subagent or background work that runs.
pub fn running_in(controller: &(impl AsWorkspace + ?Sized)) -> Vec<String> {
    of_workspace(controller)
        .into_iter()
        .filter(|tab| works(tab))
        .map(|tab| tab.title())
        .collect()
}

/// The agent tabs of every workspace that work now, by title, as quitting asks.
pub fn running() -> Vec<String> {
    all()
        .into_iter()
        .filter(|tab| works(tab) && !outlives_app(tab))
        .map(|tab| tab.title())
        .collect()
}

/// Whether `tab` works; a tab on a session of the registry it did not start leaves that to the registry's owner,
/// which names the session once (C58).
fn works(tab: &AgentTab) -> bool {
    if tab.is_driven() {
        return false;
    }
    let thread = tab.view_snapshot();
    thread.busy() || tab::delegates(&thread)
}

/// Whether the tab's own session runs on when the app quits.
fn outlives_app(tab: &AgentTab) -> bool {
    tab.state
        .borrow()
        .source()
        .tab_session()
        .is_some_and(driven::Driven::outlives_app)
}
