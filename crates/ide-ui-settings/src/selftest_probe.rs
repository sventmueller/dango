//! The self-test's hooks of `lib.rs`: the settings window's parts as the crate's [`crate::probe`] reaches them.

use objc2::rc::Retained;
use objc2::{DefinedClass, Message};
use objc2_app_kit::{NSTabViewController, NSTableView};

use crate::{agent, agents, ci, host, servers, stored_rules};

/// The controller that shows one page of the settings window at a time, once the window was built.
pub(crate) fn tabs() -> Option<Retained<NSTabViewController>> {
    let state = host::host().state();
    let sidebar = state.settings_window.sidebar.borrow();
    sidebar.as_ref().map(|sidebar| sidebar.tabs().retain())
}

/// The list of pages in the settings window's sidebar, once the window was built.
pub(crate) fn sidebar() -> Option<Retained<NSTableView>> {
    let state = host::host().state();
    let sidebar = state.settings_window.sidebar.borrow();
    sidebar
        .as_ref()
        .and_then(|sidebar| sidebar.table().map(|table| table.retain()))
}

/// Shows the page at `index` as a click on its row in the sidebar does.
pub(crate) fn select_page(index: isize) {
    let state = host::host().state();
    if let Some(sidebar) = state.settings_window.sidebar.borrow().as_ref() {
        sidebar.select(index);
    }
}

/// The language servers tab of the settings window, once it was built.
pub(crate) fn servers_tab() -> Option<Retained<servers::ServersSettings>> {
    crate::servers_tab(&host::host().state())
}

/// The list of Claude's stored rules in the Agents tab, once the settings window was built.
pub(crate) fn stored_rules() -> Option<Retained<stored_rules::StoredRules>> {
    crate::agents_tab_now(&host::host().state()).map(|agents| agents.stored_rules())
}

/// What the Agents tab shows, line by line.
pub(crate) fn agents_lines() -> Vec<String> {
    crate::agents_tab_now(&host::host().state())
        .map(|agents| agents.lines())
        .unwrap_or_default()
}

/// Opens the ACP registry's window as the Agents tab's button does; whether the tab was there to do it.
pub(crate) fn open_register() -> bool {
    let Some(agents) = crate::agents_tab_now(&host::host().state()) else {
        return false;
    };
    agents::open_register(&agents);
    true
}

/// The CI tab of the open settings window.
pub(crate) fn ci_tab() -> Option<Retained<ci::CiSettings>> {
    host::host()
        .state()
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(_, controller)| controller.ivars().ci.clone())
}

/// The Agent tab of the open settings window.
pub(crate) fn agent_tab() -> Option<Retained<agent::AgentSettings>> {
    host::host()
        .state()
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(_, controller)| controller.ivars().agent.clone())
}

/// The keys the open dictation tab shows: one line per provider.
#[cfg(feature = "dictation")]
pub(crate) fn dictation_keys() -> Vec<String> {
    host::host()
        .state()
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(_, controller)| crate::dictation::key_lines(&controller.ivars().dictation))
        .unwrap_or_default()
}

/// Whether the open dictation tab offers Lowspeak's choices and shows a missing model's download.
#[cfg(feature = "dictation")]
pub(crate) fn dictation_rows() -> (bool, bool) {
    host::host()
        .state()
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(_, controller)| crate::dictation::rows_shown(&controller.ivars().dictation))
        .unwrap_or_default()
}
