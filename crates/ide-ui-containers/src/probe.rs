//! The self-test's one way into a window's Containers panel: what it shows as plain data, and the actions its
//! controls and the Containers menu run.

use std::path::Path;

pub use ide_docker::board::Look;

use crate::commands::{command_item, perform, validate};
use crate::host::{State, of};
use crate::model::{COMMANDS, Reach};
use ide_ui_common::workspace_host::Workspace;

/// A row of the panel: its level, label, detail and look.
pub type Row = (usize, String, String, Look);

/// Whether `window` has a Containers panel yet.
pub fn attached(state: &State, window: Workspace) -> bool {
    of(state, window).is_some()
}

/// The panel's rows and the note it shows, nothing while `window` has no panel.
pub fn shown(state: &State, window: Workspace) -> (Vec<Row>, String) {
    of(state, window).map(|panel| panel.shown()).unwrap_or_default()
}

/// How far the panel reached Docker.
pub fn reach(state: &State, window: Workspace) -> Option<Reach> {
    of(state, window).map(|panel| panel.reach())
}

/// The Docker context the panel reads.
pub fn context(state: &State, window: Workspace) -> Option<String> {
    of(state, window).map(|panel| panel.flow().context().unwrap_or_default().to_string())
}

/// Whether the panel read Docker at all.
pub fn started(state: &State, window: Workspace) -> bool {
    of(state, window).is_some_and(|panel| panel.started())
}

/// Whether the panel watches `docker events`.
pub fn watching(state: &State, window: Workspace) -> bool {
    of(state, window).is_some_and(|panel| panel.watching())
}

/// Whether a retry waits for the panel to show.
pub fn waiting(state: &State, window: Workspace) -> bool {
    of(state, window).is_some_and(|panel| panel.waiting())
}

/// Selects the row labelled `label`; whether the list selected it.
pub fn select(state: &State, window: Workspace, label: &str) -> bool {
    of(state, window).is_some_and(|panel| panel.select(label))
}

/// Preloads with the stand-ins in `path` in place of the login shell's PATH, while the panel stays hidden.
pub fn preload_with(state: &State, window: Workspace, path: &Path) {
    if let Some(panel) = of(state, window) {
        panel.preload_with(path);
    }
}

/// Reads Docker again with the stand-ins in `path` in place of the login shell's PATH.
pub fn set_path(state: &State, window: Workspace, path: &Path) {
    if let Some(panel) = of(state, window) {
        panel.set_path(path);
    }
}

/// Reads the containers again as the timer for their ages does.
pub fn age_now(state: &State, window: Workspace) {
    if let Some(panel) = of(state, window) {
        panel.age_now();
    }
}

/// Ends the panel's watch of `docker events`.
pub fn stop_watching(state: &State, window: Workspace) {
    if let Some(panel) = of(state, window) {
        panel.tell(crate::flow::Event::Closed);
    }
}

/// Does the command titled `title` in `window`; whether there is one.
pub fn perform_titled(state: &State, window: Workspace, title: &str) -> bool {
    match COMMANDS.iter().find(|c| c.title() == title) {
        Some(command) => {
            perform(state, window, command.tag());
            true
        }
        None => false,
    }
}

/// Whether the Containers menu's item titled `title` is enabled in `window`.
pub fn enabled(state: &State, window: Workspace, title: &str) -> bool {
    COMMANDS
        .iter()
        .find(|c| c.title() == title)
        .is_some_and(|c| validate(state, window, &command_item(window.mtm(), *c)))
}
