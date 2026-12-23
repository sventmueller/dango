//! The end of an agent tab: closed by the user, with its workspace, or as the app quits.

use ide_ui_common::workspace_host::AsWorkspace;

use crate::{AgentKey, AgentTab, State, agent_panel, host, plan_docs};

/// Forgets the tab with `key` among the agent tabs `state` holds and ends its session.
pub(crate) fn remove(state: &State, key: AgentKey) {
    let removed = {
        let mut tabs = state.agent_tabs.tabs.borrow_mut();
        tabs.iter()
            .position(|t| t.key == key)
            .map(|position| tabs.remove(position))
    };
    if let Some(tab) = removed {
        close(&tab);
        tab.parking.close(&tab);
        host::host().thread_changed(&tab);
        if let Some(controller) = tab.controller() {
            plan_docs::doc::close_all(&state.plan.docs, &controller, key);
            agent_panel::changed(state, &controller);
        }
        ide_core::memory::give_back_soon();
    }
}

/// Ends the sessions of a workspace that closes and lets go of its Agents panel.
pub fn workspace_closed(controller: &(impl AsWorkspace + ?Sized)) {
    let state = host::state();
    let workspace = controller.as_workspace();
    for tab in state.tabs_of(&workspace) {
        remove(&state, tab.key);
    }
    agent_panel::detach(&state, &workspace);
}

/// Ends every session as the app quits; their processes get the supervisor's grace.
pub fn quit() {
    let state = host::state();
    for tab in state.tabs() {
        remove(&state, tab.key);
    }
    if let Some(registry) = state.registry() {
        registry.stop_all();
    }
}

/// Ends the session of `tab`, as it closes, and lets go of the timeline's cards.
fn close(tab: &AgentTab) {
    tab.persist();
    tab.outbox.close(tab);
    let source = tab.state.borrow_mut().end();
    source.end();
    tab.conversation().closed();
}
