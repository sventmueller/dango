//! The debugger (E94): the panel with sessions, threads, call stacks and breakpoints, the inspector with the
//! selected frame's variables and watch expressions, the Debug menu, the debug console as a tab, and the breakpoints
//! and paused place the app's editors draw. The protocol and the adapters are `ide_dap`'s; the crate knows a window
//! by its id and reaches the app's editors and terminals through its `Host` (E99).
//!
//! From the bottom up: what the panel keeps (`lists`, `redraw`, `running`, `picking`, `start`, `configurations`,
//! `console`, `consoles`, `agents`, `ui`); `panel`; `host`, which finds it; `there`, `asks` and `gutter`; the panel's parts
//! `views`, `rows`, `values`, `typing`, `launch` and `sheets`; `chooser`, `controller`, `actions` and `session`;
//! `commands` and `agent_tools`. A lower layer calls a higher one only as a method of `DebugPanel`.
//!
//! The breakpoint menu items of a line carry what they change, and read it back:
//!
//! ```
//! use ide_ui_debug::gutter::words;
//! use ide_ui_debug::model::breakpoints::Look;
//!
//! assert!(words(Some(Look::Enabled), false, 4).is_some_and(|w| w.ends_with('5')));
//! assert!(words(None, false, 4).is_none());
//! ```

mod actions;
pub mod agent_tools;
mod agents;
mod asks;
mod chooser;
mod commands;
mod configurations;
mod console;
mod consoles;
mod controller;
pub mod gutter;
mod host;
pub use ide_dap::model;
mod launch;
mod lists;
mod panel;
mod picking;
mod redraw;
mod rows;
mod running;
mod session;
mod sheets;
mod start;
mod there;
mod typing;
mod ui;
mod values;
mod views;

use std::path::Path;
use std::rc::Rc;

use ide_dap::persisted::ConsoleLine;
use ide_ui_common::{
    workbench::{Panel, Panels},
    workspace_host::{TabId, Workspace},
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::NSMenuItem;

pub use host::{Host, State, install};
pub use panel::DebugPanel;

/// Puts the debugger of `window`'s folder in place, with the breakpoints and watches the project kept.
pub fn attach(state: &State, window: Workspace) {
    if let Some(root) = window.project_root() {
        DebugPanel::attach(state, &window, root);
    }
}

pub fn of(state: &State, window: Workspace) -> Option<Retained<DebugPanel>> {
    state.panels.of(window)
}

/// The user trusts `root` now, or lets its remote workspace run programs on its server: its configurations are read
/// again if they were, and sessions may start.
pub fn trust_changed(state: &State, root: &Path) {
    if let Some(panel) = state.panels.for_root(root).into_iter().next() {
        panel.configure_again();
        panel.refresh();
    }
}

/// The `.vscode/launch.json` of `root` changed: its configurations are read again if they were.
pub fn launch_changed(state: &State, root: &Path) {
    for panel in state.panels.for_root(root) {
        panel.configure_again();
    }
}

/// `window` closes: its sessions stop, a launched program with them, an attached one let go, and its panel goes.
pub fn window_closed(state: &State, window: Workspace) {
    if let Some(panel) = state.panels.of(window) {
        panel.end_all();
    }
    state.panels.detach(window);
}

/// The Debug menu of the menu bar; `key` gives each command's shortcut.
pub fn menu(state: &Rc<State>, mtm: MainThreadMarker, key: &dyn Fn(&str) -> String) -> Retained<NSMenuItem> {
    let target = state.commands.get_or_init(|| commands::target(mtm, state));
    commands::menu(mtm, key, target)
}

/// Debugs one test of the Tests panel in `window`, named `name`, and shows the Debug panel.
pub fn debug_test(state: &State, window: Workspace, name: String, program: ide_dap::TestProgram) {
    window.parts_ready();
    if let Some(panel) = state.panels.of(window) {
        window.activate_panel(Panel::Debug);
        panel.debug_test(name, program);
    }
}

/// The document `tab` of `window` closes; a console among them is forgotten.
pub fn closing(state: &State, window: Workspace, tab: TabId) {
    if let Some(panel) = state.panels.of(window) {
        panel.ivars().consoles.closed(tab);
    }
}

/// The name and history of the console in tab `tab`, for the layout.
pub fn console_of_tab(state: &State, window: Workspace, tab: TabId) -> Option<(String, Vec<ConsoleLine>)> {
    let console = state.panels.of(window)?.ivars().consoles.of_tab(tab)?;
    let title = console.title.borrow().clone();
    Some((title, console.lines()))
}

/// Opens a console that came back with the layout, finished and only to read; no session starts.
pub fn reopen_console(state: &State, window: Workspace, title: &str, history: Vec<ConsoleLine>) -> bool {
    let Some(panel) = state.panels.of(window).filter(|_| window.is_open()) else {
        return false;
    };
    panel
        .ivars()
        .consoles
        .reopen(ProtocolObject::from_ref(&*panel), &window, title, history);
    true
}

/// The debug sessions of `window` for the activity view: id, name and how it stands.
pub fn activity(state: &State, window: Workspace) -> Vec<(u64, String, String)> {
    let Some(panel) = state.panels.of(window) else {
        return Vec::new();
    };
    let model = panel.read();
    model
        .sessions
        .iter()
        .filter(|s| !s.is_over())
        .map(|s| (s.id, s.name.clone(), rows::phase_words(s)))
        .collect()
}

/// Shows the debug panel of `window`, as the activity view's "Zeigen" does.
pub fn show(window: Workspace) {
    window.activate_panel(Panel::Debug);
}

/// Stops the session `id` of `window`, as the activity view's "Stopp" does.
pub fn stop(state: &State, window: Workspace, id: u64) {
    if let Some(session) = state.panels.of(window).and_then(|p| p.ivars().running.get(id)) {
        session.stop();
    }
}

#[cfg(feature = "selftest")]
pub mod probe;
