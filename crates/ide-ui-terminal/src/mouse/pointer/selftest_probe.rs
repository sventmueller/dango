//! The self-test's hooks of `pointer.rs`.

use super::*;

/// Whether the pointing hand shows over `view`.
pub(crate) fn hand(view: &TerminalView) -> bool {
    view.ivars().mouse.pointer.hand.get()
}

/// The file a ⌘-click at screen cell `point` of `view` looks for, resolved as the click resolves it.
pub(crate) fn link_target(view: &TerminalView, point: Point) -> Option<PathBuf> {
    let screen = view.ivars().screen.snapshot()?;
    let file = links::path_at(&screen.rows, point)?;
    Some(named_at(view, &file.path, point))
}
