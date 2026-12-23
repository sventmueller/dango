//! The self-test's hooks of `view3d.rs`.

use super::*;

/// The kind of camera the window puts over the program's in `view`; none while the program's own shows.
pub(crate) fn camera_3d(view: &TerminalView) -> Option<CameraKind> {
    view.ivars().view3d.kind.get()
}

/// Where `location` in `view` lies in the terminal as it shows flat, as the mouse finds it.
pub(crate) fn flat_point(view: &TerminalView, location: NSPoint) -> Option<NSPoint> {
    view.ivars().view3d.flat_location(view, location)
}
