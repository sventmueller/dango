//! The self-test's hooks of `view3d.rs`.

use super::*;

impl TerminalView {
    /// The kind of camera the window puts over the program's; none while the program's own shows.
    pub(crate) fn camera_3d(&self) -> Option<CameraKind> {
        self.ivars().view3d.kind.get()
    }

    /// Where `location` in the view lies in the terminal as it shows flat, as the mouse finds it.
    pub(crate) fn flat_point(&self, location: NSPoint) -> Option<NSPoint> {
        self.ivars().view3d.flat_location(self, location)
    }
}
