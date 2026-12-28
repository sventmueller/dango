//! The Automation module of a window (phase 41): the panel beside the activity bar with the automations of the window's
//! workspace and what waits for the user, and the tab that sets one up and shows its runs. The server runs them; this
//! crate asks it through the app, its [`Host`].

pub mod host;
pub mod lines;
pub mod model;
mod panel;
#[cfg(feature = "selftest")]
pub mod probe;
mod tab;
mod when;

use std::rc::Rc;

use ide_ui_common::workspace_host::Workspace;
use objc2_foundation::NSUUID;

pub use host::{Answer, Host, OpenHost, Place, ServerHost, State, Then, install};
pub use tab::{KeptAutomation, kept_tab, reopen};

fn new_id() -> String {
    NSUUID::UUID().UUIDString().to_string()
}

/// The window shows a folder: its panel lists the automations of the folder's workspace.
pub fn attach(state: &Rc<State>, window: Workspace) {
    window_closed(state, window);
    let panel = panel::AutomationPanel::new(state, window);
    state.panels.insert(state.panels.next_id(), panel.clone());
    panel.show_in(window);
    panel.read();
}

/// The window shows its Automation panel: it reads the server's list anew.
pub fn shown(state: &State, window: Workspace) {
    if let Some(panel) = host::of(state, window) {
        panel.read();
    }
}

/// The window's folder closes: its panel stops reading and goes.
pub fn window_closed(state: &State, window: Workspace) {
    if let Some(panel) = host::of(state, window) {
        panel.stop();
    }
    state.panels.detach(window);
}
