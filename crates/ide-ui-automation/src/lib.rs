//! The Automation module of a window (phase 41): the panel beside the activity bar with the automations of the window's
//! workspace and what waits for the user, and the tab that sets one up and shows its runs. The server runs them; this
//! crate asks it through the app, its [`Host`].

pub mod arguments;
mod commands;
pub mod draft;
pub mod host;
pub mod lines;
pub mod model;
pub mod needs;
mod orders;
mod panel;
#[cfg(feature = "selftest")]
pub mod probe;
pub mod services;
mod shared;
mod state;
mod switch;
mod tab;
mod template_sheet;
pub mod when;

use std::rc::Rc;

use ide_ui_common::workspace_host::Workspace;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

pub use host::{Answer, Host, OpenHost, Place, ServerHost, ServicesAnswer, ServicesHost, ServicesThen, Then, install};
pub use state::State;
pub use tab::KeptAutomation;

/// The window shows a folder: its panel lists the automations of the folder's workspace.
pub fn attach(state: &Rc<State>, window: Workspace) {
    window_closed(state, window);
    let panel = panel::AutomationPanel::new(&state.tabs, window);
    state.panels.insert(state.panels.next_id(), panel.clone());
    panel.show_in(window);
    panel.read();
}

/// The window shows its Automation panel: it reads the server's list anew.
pub fn shown(state: &State, window: Workspace) {
    if let Some(panel) = state.panel_of(window) {
        panel.read();
    }
}

/// The window's folder closes: its panel stops reading and goes.
pub fn window_closed(state: &State, window: Workspace) {
    if let Some(panel) = state.panel_of(window) {
        panel.stop();
    }
    state.panels.detach(window);
}

/// What the layout keeps of the tab with `key`; none for a new automation nobody saved.
pub fn kept_tab(state: &State, key: &str) -> Option<KeptAutomation> {
    state.tabs.kept(key)
}

/// Opens the tab of `kept` that came back with the layout; whether it opened.
pub fn reopen(state: &State, window: Workspace, kept: &KeptAutomation) -> bool {
    tab::open(&state.tabs, window, &kept.automation)
}

/// "Neue Automation aus Vorlage …" for the File menu.
pub fn file_items(mtm: MainThreadMarker, state: &Rc<State>) -> Vec<Retained<NSMenuItem>> {
    let target = state
        .commands
        .get_or_init(|| commands::Commands::new(mtm, state).into_super());
    commands::items(mtm, target)
}
