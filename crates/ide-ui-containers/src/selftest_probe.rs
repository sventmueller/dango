//! The self-test's hooks of `lib.rs`.

use super::*;
use crate::model::COMMANDS;

/// The panel of `window`, for the self-test.
pub fn panel_of(state: &State, window: Workspace) -> Option<Retained<ContainersPanel>> {
    of(state, window)
}

/// Does the command titled `title` in `window`, for the self-test; whether there is one.
pub fn perform_titled(state: &State, window: Workspace, title: &str) -> bool {
    match COMMANDS.iter().find(|c| c.title() == title) {
        Some(command) => {
            perform(state, window, command.tag());
            true
        }
        None => false,
    }
}

/// Whether the Containers menu's item titled `title` is enabled in `window`, for the self-test.
pub fn enabled(state: &State, window: Workspace, title: &str) -> bool {
    COMMANDS
        .iter()
        .find(|c| c.title() == title)
        .is_some_and(|c| validate(state, window, &command_item(window.mtm(), *c)))
}
