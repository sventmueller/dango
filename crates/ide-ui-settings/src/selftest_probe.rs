//! The self-test's hooks of `lib.rs`: the settings window's parts as the crate's [`crate::probe`] reaches them.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, Message};
use objc2_app_kit::{NSTabViewController, NSTableView};

use crate::state::Shown;
use crate::{agent, agents, ci, host, server, servers, stored_rules};

/// The settings window, once it was built.
pub(crate) fn shown() -> Option<Rc<dyn Shown>> {
    host::host().state().shown()
}

/// The Agents tab of the settings window, once it was built.
pub(crate) fn agents_tab() -> Option<Retained<agents::AgentsSettings>> {
    shown().map(|shown| shown.built().controller.ivars().agents.clone())
}

/// The Server page, once the settings window was built.
pub(crate) fn server_page() -> Option<Retained<server::ServerSettings>> {
    shown().map(|shown| shown.built().controller.ivars().server.clone())
}

/// The controller that shows one page of the settings window at a time, once the window was built.
pub(crate) fn tabs() -> Option<Retained<NSTabViewController>> {
    shown().map(|shown| shown.built().sidebar.tabs().retain())
}

/// The list of pages in the settings window's sidebar, once the window was built.
pub(crate) fn sidebar() -> Option<Retained<NSTableView>> {
    shown().and_then(|shown| shown.built().sidebar.table().map(|table| table.retain()))
}

/// Shows the page at `index` as a click on its row in the sidebar does.
pub(crate) fn select_page(index: isize) {
    if let Some(shown) = shown() {
        shown.select(index);
    }
}

/// The language servers tab of the settings window, once it was built.
pub(crate) fn servers_tab() -> Option<Retained<servers::ServersSettings>> {
    shown().map(|shown| shown.built().controller.ivars().servers.clone())
}

/// The list of Claude's stored rules in the Agents tab, once the settings window was built.
pub(crate) fn stored_rules() -> Option<Retained<stored_rules::StoredRules>> {
    agents_tab().map(|agents| agents.stored_rules())
}

pub(crate) fn agents_lines() -> Vec<String> {
    agents_tab().map(|agents| agents.lines()).unwrap_or_default()
}

/// Which agents the Agents tab's switches say new tabs offer, by id.
pub(crate) fn offered_agents() -> Vec<(String, bool)> {
    agents_tab().map(|agents| agents.offers()).unwrap_or_default()
}

/// Opens the ACP registry's window as the Agents tab's button does; whether the tab was there to do it.
pub(crate) fn open_register() -> bool {
    let Some(agents) = agents_tab() else {
        return false;
    };
    agents::open_register(&agents);
    true
}

pub(crate) fn ci_tab() -> Option<Retained<ci::CiSettings>> {
    shown().map(|shown| shown.built().controller.ivars().ci.clone())
}

pub(crate) fn agent_tab() -> Option<Retained<agent::AgentSettings>> {
    shown().map(|shown| shown.built().controller.ivars().agent.clone())
}

/// The keys the open dictation tab shows: one line per provider.
#[cfg(feature = "dictation")]
pub(crate) fn dictation_keys() -> Vec<String> {
    shown()
        .map(|shown| crate::dictation::key_lines(&shown.built().controller.ivars().dictation))
        .unwrap_or_default()
}

/// Whether the open dictation tab offers Lowspeak's choices and shows a missing model's download.
#[cfg(feature = "dictation")]
pub(crate) fn dictation_rows() -> (bool, bool) {
    shown()
        .map(|shown| crate::dictation::rows_shown(&shown.built().controller.ivars().dictation))
        .unwrap_or_default()
}
