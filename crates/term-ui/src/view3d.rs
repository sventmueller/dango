//! The terminal shown in 3D (F224): the window's toggle runs through flat, orthographic, perspective and the Möbius
//! band over whatever camera the program set, and the mouse finds the cell under it through the same projection the
//! renderer draws with.

use objc2::DefinedClass;
use objc2_foundation::NSPoint;
use term_session::ratty::{Camera, CameraKind};

use crate::view::TerminalView;

impl TerminalView {
    /// Shows the terminal in the next way of the four, back to flat after the Möbius band.
    pub fn cycle_3d(&self) {
        let next = match self.ivars().state.view3d.get() {
            None => Some(CameraKind::Ortho),
            Some(CameraKind::Ortho) => Some(CameraKind::Persp),
            Some(CameraKind::Persp) => Some(CameraKind::Mobius),
            Some(CameraKind::Mobius | CameraKind::Flat) => None,
        };
        self.ivars().state.view3d.set(next);
        self.refresh(true);
    }

    /// The camera the window puts over the program's.
    pub(crate) fn view_override(&self) -> Option<Camera> {
        self.ivars().state.view3d.get().map(|kind| Camera {
            kind,
            ..Camera::default()
        })
    }

    /// The camera the view shows its terminal through, where it is not flat.
    pub(crate) fn camera_3d(&self) -> Option<Camera> {
        let program = self.ivars().screen.borrow().as_ref().map(|screen| screen.camera.0);
        self.view_override()
            .or(program)
            .filter(|camera| camera.kind != CameraKind::Flat)
    }

    /// Where `location` in the view lies in the terminal as it shows flat; none where the surface does not cover it.
    pub(crate) fn flat_location(&self, location: NSPoint) -> Option<NSPoint> {
        let Some(camera) = self.camera_3d() else {
            return Some(location);
        };
        let bounds = self.bounds();
        let (x, y) = term_render::surface_point(
            &camera,
            (bounds.size.width, bounds.size.height),
            (location.x, location.y),
        )?;
        Some(NSPoint::new(x, y))
    }
}
