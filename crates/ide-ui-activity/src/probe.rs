//! What the self-test reads from and does with the activity popover.

use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use crate::State;

/// The lines of the open popover, each with its buttons; none while it is closed.
pub fn lines(state: &State) -> Option<Vec<String>> {
    crate::popover::lines(state)
}

/// Opens the popover with what runs in `workspace`, as its toolbar item does: its lines and the item's tooltip.
pub fn inspect(state: &State, workspace: WorkspaceId) -> (Vec<String>, String) {
    crate::popover::inspect(state, workspace)
}

pub fn close(state: &State) {
    crate::popover::close(state);
}

/// Clicks the first button of the open popover titled `title`; whether there was one.
pub fn press(state: &State, title: &str) -> bool {
    crate::popover::press(state, title)
}

/// The content of the open popover, for a picture.
pub fn view(state: &State) -> Option<Retained<NSView>> {
    crate::popover::view(state)
}

/// The content the popover has or had when it last showed, for pictures and the accessibility walk.
pub fn content(state: &State) -> Option<Retained<NSView>> {
    crate::popover::content(state)
}

/// How often the popover changed the texts of its rows in place.
pub fn updated_in_place() -> usize {
    crate::popover::updated_in_place()
}
