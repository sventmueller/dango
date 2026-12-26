//! What a workspace's window and server have its agent tabs do: take its trust, start again, show themselves and what
//! they work on, and take the keyboard focus.

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::workspace_host::{AsWorkspace, Workspace};

use crate::opening::open_agent;
use crate::tab_ref::TabRef;
use crate::{Agent, State, tab_trust, work};

/// Has the agent tabs working in `base` whose session ended start it again, continuing their conversation, once they
/// are in front or get a prompt, as when a remote workspace's connection came back; parked tabs stay parked. Tabs that
/// waited for the user to let the workspace run programs on its server start at once once that is allowed.
pub fn resume_in(state: &State, base: &Path) {
    for tab in state.tabs().into_iter().filter(|tab| tab.cwd().starts_with(base)) {
        let (ended, waits) = {
            let model = tab.state.borrow();
            let waits = matches!(model.problem(), Some(crate::source::Problem::NotRunThere));
            (matches!(model.source(), crate::source::Source::Idle), waits)
        };
        if waits {
            if crate::host::host().runs_there(tab.cwd()) == Some(true) {
                tab.launcher.start(&tab);
            }
        } else if ended && !tab.parking.is_parked() {
            tab.parking.defer();
            tab.parking.wake_deferred(&tab);
        }
    }
}

/// The trust of `workspace` changed: its agent tabs `state` holds now show it and start their sessions again with the
/// configuration it now allows; tabs that open later, as a restored workspace's do, start with it anyway.
pub fn trust_changed(state: &State, workspace: &Workspace) {
    let tabs: Vec<TabRef> = state.tabs_of(workspace).iter().map(|tab| TabRef::of(tab)).collect();
    if tabs.is_empty() {
        return;
    }
    ide_ui_common::util::main_soon(move || {
        for tab in tabs.iter().filter_map(TabRef::get) {
            tab_trust::moved(&tab);
        }
    });
}

/// A tab of `controller`'s window came to the front: an AI tab whose composer kept the focus offers the editor's
/// selection again, since the focus of a window tab does not move when another tab comes forward.
pub fn came_to_front(state: &State, controller: &(impl AsWorkspace + ?Sized)) {
    for tab in state.tabs_of(&controller.as_workspace()) {
        if tab.views.composer().has_focus() {
            tab.offer_selection();
        }
    }
}

/// Catches up the tab in front after the app switched workspaces or tabs.
pub fn show_pending(state: &State, controller: &(impl AsWorkspace + ?Sized)) {
    for tab in state
        .tabs_of(&controller.as_workspace())
        .iter()
        .filter(|tab| tab.is_shown())
    {
        tab.show_pending();
    }
}

/// Opens the list of `part` of the session in the agent tab the workspace shows, among those `state` holds.
pub fn show_work(state: &State, controller: &(impl AsWorkspace + ?Sized), part: work::Part) {
    if let Some(tab) = state
        .tabs_of(&controller.as_workspace())
        .into_iter()
        .find(|t| t.is_shown())
    {
        tab.show_work(part, None);
    }
}

/// Whether the workspace shows an agent tab, among those `state` holds, whose list of `part` has anything to show.
pub fn can_show_work(state: &State, controller: &(impl AsWorkspace + ?Sized), part: work::Part) -> bool {
    (state.tabs_of(&controller.as_workspace()))
        .into_iter()
        .find(|t| t.is_shown())
        .is_some_and(|t| t.has_work(part))
}

/// Moves the keyboard focus into the composer of the agent tab in front, or back out of it (⌘Esc); opens a Claude
/// tab when the workspace has none.
pub fn toggle_focus(state: &Rc<State>, controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    let tabs = state.tabs_of(controller);
    // Every window tab keeps a focus of its own, also one behind the tab in front.
    if let Some(focused) = tabs.iter().find(|t| t.is_shown() && t.composer_has_focus()) {
        focused.leave_focus();
        return;
    }
    let shown = tabs.iter().find(|t| t.is_shown()).or_else(|| tabs.last()).cloned();
    match shown {
        Some(tab) => {
            tab.select();
            tab.focus_composer();
        }
        None => {
            if let Some(tab) = open_agent(state, controller, Agent::Claude, None) {
                tab.focus_composer();
            }
        }
    }
}
