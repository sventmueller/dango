//! The settings window (⌘,), with a page per area in its sidebar: General, Server, Terminal, CI, Agents, Software
//! Factory, the own agent, language servers, with the feature `dictation` Dictation, and edit prediction. What a tab
//! shows and writes back is decided in [`model`] without AppKit (E98); what it needs of the app beyond the settings
//! file it reaches through its [`Host`] (E99). The app keeps the crate's [`State`] in its context and hands it to the
//! functions that open the window or tell it of a change.

mod agent;
mod agents;
mod ci;
mod commit_message;
#[cfg(feature = "dictation")]
mod dictation;
mod editor;
mod form;
mod general;
mod host;
pub mod keys;
mod list_bar;
pub mod model;
mod orders;
mod predict;
#[cfg(feature = "selftest")]
pub mod probe;
mod server;
mod server_network;
mod servers;
mod stored_rules;
mod sync;
mod terminal;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::NSWindow;

use crate::general::SettingsController;

#[cfg(feature = "dictation")]
pub use host::DictationHost;
pub use host::{AgentsHost, CiHost, GeneralHost, Host, OrdersHost, ServerHost, StateHost, SyncHost, install};
pub use predict::prediction_changed;
pub use stored_rules::remember as remember_claude_rules;

/// Where the Server page sits in the sidebar.
const SERVER_TAB: isize = 1;
/// Where the CI page sits in the sidebar.
const CI_TAB: isize = 3;
/// Where the Agents page sits in the sidebar.
const AGENTS_TAB: isize = 4;
/// Where the own agent's page sits in the sidebar.
const AGENT_TAB: isize = 6;
/// Where the dictation page sits in the sidebar.
#[cfg(all(feature = "dictation", feature = "selftest"))]
const DICTATION_TAB: isize = 8;
/// Where the page of edit prediction sits in the sidebar: the last.
const PREDICTION_TAB: isize = if cfg!(feature = "dictation") { 9 } else { 8 };

/// The settings window and the parts of it on view.
#[derive(Default)]
pub struct State {
    settings_window: SettingsWindow,
    agent_registry: agents::AgentRegistryWindow,
    commit_message_settings: commit_message::CommitMessageShown,
    editor_settings: editor::EditorSettingsShown,
    prediction: predict::PredictionShown,
    /// The object the sync's switch in the General tab sends its actions to.
    sync_target: RefCell<Option<Retained<objc2::runtime::NSObject>>>,
}

/// The settings window while it exists, with its controller.
#[derive(Default)]
struct SettingsWindow {
    window: RefCell<Option<(Retained<NSWindow>, Retained<SettingsController>)>>,
    sidebar: RefCell<Option<Retained<window::Sidebar>>>,
    /// The watches that keep what the pages build later at the interface size.
    watches: RefCell<Vec<ide_ui_common::util::Observation>>,
}

/// Brings the settings window to the front, building it the first time.
pub fn show(state: &Rc<State>, mtm: MainThreadMarker) {
    {
        let mut cell = state.settings_window.window.borrow_mut();
        let (window, controller) = cell.get_or_insert_with(|| {
            let (window, controller, sidebar, watches) = window::build(state, mtm);
            *state.settings_window.sidebar.borrow_mut() = Some(sidebar);
            *state.settings_window.watches.borrow_mut() = watches;
            (window, controller)
        });
        reload_pages(state, controller);
        window.makeKeyAndOrderFront(None);
    }
    if let Some(sidebar) = state.settings_window.sidebar.borrow().as_ref() {
        sidebar.follow_pages();
        sidebar.align();
    }
}

/// Shows on every page what the settings hold now.
fn reload_pages(state: &State, controller: &SettingsController) {
    controller.reload();
    controller.ivars().server.reload();
    controller.ivars().terminal.reload();
    controller.ivars().ci.reload();
    controller.ivars().agents.reload(state);
    controller.ivars().orders.reload();
    controller.ivars().agent.reload();
    controller.ivars().servers.reload();
    #[cfg(feature = "dictation")]
    controller.ivars().dictation.reload();
    editor::reload(state);
}

/// Changes the settings showed did not reach the disk after all; an open settings window shows what is stored again.
pub fn settings_unwritten(state: &State) {
    if let Some((_, controller)) = state.settings_window.window.borrow().as_ref() {
        reload_pages(state, controller);
        commit_message::reload(state);
        prediction_changed(state);
    }
}

pub fn show_prediction(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, PREDICTION_TAB);
}

pub fn show_server(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, SERVER_TAB);
}

pub fn show_ci(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, CI_TAB);
}

pub fn show_agent(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, AGENT_TAB);
}

pub fn show_agents(state: &Rc<State>, mtm: MainThreadMarker) {
    show_tab(state, mtm, AGENTS_TAB);
}

/// The agents changed, such as an installation that finished; the windows offer them anew and an open settings
/// window shows them again.
pub fn agents_changed(state: &State) {
    host::host().agents_changed();
    if let Some(agents) = agents_tab_now(state) {
        agents.reload(state);
    }
}

/// Something else changed the settings, another Mac, a menu or the sidebar; an open settings window shows the General
/// tab's again.
pub fn settings_changed(state: &State) {
    if let Some((_, controller)) = state.settings_window.window.borrow().as_ref() {
        controller.reload();
        editor::reload(state);
    }
}

/// Something else changed the CI settings; an open settings window shows them again.
pub fn ci_changed(state: &State) {
    if let Some((_, controller)) = state.settings_window.window.borrow().as_ref() {
        controller.ivars().ci.reload();
    }
}

/// The settings window, if it was opened.
pub fn window(state: &State) -> Option<Retained<NSWindow>> {
    state
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(window, _)| window.clone())
}

/// Where the built-in languages' servers are, as a survey found them; an open settings window shows it.
fn servers_found(lines: Vec<(String, String)>) {
    if let Some(servers) = servers_tab(&host::host().state()) {
        servers.found(lines);
    }
}

/// The language servers tab of the settings window, once it was built.
fn servers_tab(state: &State) -> Option<Retained<servers::ServersSettings>> {
    state
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(_, controller)| controller.ivars().servers.clone())
}

/// The Agents tab of the settings window, once it was built.
fn agents_tab_now(state: &State) -> Option<Retained<agents::AgentsSettings>> {
    state
        .settings_window
        .window
        .borrow()
        .as_ref()
        .map(|(_, controller)| controller.ivars().agents.clone())
}

fn show_tab(state: &Rc<State>, mtm: MainThreadMarker, tab: isize) {
    show(state, mtm);
    if let Some(sidebar) = state.settings_window.sidebar.borrow().as_ref() {
        sidebar.select(tab);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
