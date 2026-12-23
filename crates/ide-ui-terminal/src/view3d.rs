//! The terminal shown in 3D (F224): the window's toggle runs through flat, orthographic, perspective and the Möbius
//! band over whatever camera the program set, and the mouse finds the cell under it through the same projection the
//! renderer draws with.

use std::cell::Cell;

use ide_terminal::ratty::{Camera, CameraKind};
use objc2::DefinedClass;
use objc2_foundation::NSPoint;

use crate::view::TerminalView;

/// How the window shows a terminal view in 3D, whatever the program's camera says (F224).
#[derive(Default)]
pub(crate) struct View3d {
    kind: Cell<Option<CameraKind>>,
}

impl View3d {
    /// The camera the window puts over the program's.
    pub(crate) fn camera(&self) -> Option<Camera> {
        self.kind.get().map(|kind| Camera {
            kind,
            ..Camera::default()
        })
    }

    /// The camera the view shows its terminal through, where it is not flat.
    fn shown_camera(&self, view: &TerminalView) -> Option<Camera> {
        let program = view.ivars().screen.snapshot().map(|screen| screen.camera.0);
        self.camera()
            .or(program)
            .filter(|camera| camera.kind != CameraKind::Flat)
    }

    /// Where `location` in `view` lies in the terminal as it shows flat; none where the surface does not cover it.
    pub(crate) fn flat_location(&self, view: &TerminalView, location: NSPoint) -> Option<NSPoint> {
        let Some(camera) = self.shown_camera(view) else {
            return Some(location);
        };
        let bounds = view.bounds();
        let (x, y) = ide_ui_terminal_render::surface_point(
            &camera,
            (bounds.size.width, bounds.size.height),
            (location.x, location.y),
        )?;
        Some(NSPoint::new(x, y))
    }
}

/// The way the window shows a terminal after `kind`, none for the program's own.
fn next(kind: Option<CameraKind>) -> Option<CameraKind> {
    match kind {
        None => Some(CameraKind::Ortho),
        Some(CameraKind::Ortho) => Some(CameraKind::Persp),
        Some(CameraKind::Persp) => Some(CameraKind::Mobius),
        Some(CameraKind::Mobius | CameraKind::Flat) => None,
    }
}

impl TerminalView {
    /// Shows the terminal in the next way of the four, back to flat after the Möbius band.
    pub fn cycle_3d(&self) {
        let kind = &self.ivars().view3d.kind;
        kind.set(next(kind.get()));
        self.ivars().screen.refresh(self, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_toggle_comes_back_to_the_programs_own_view_after_three_others() {
        let ways: Vec<_> =
            std::iter::successors(Some(None), |kind| Some(next(*kind)).filter(Option::is_some)).collect();
        assert_eq!(
            ways,
            [
                None,
                Some(CameraKind::Ortho),
                Some(CameraKind::Persp),
                Some(CameraKind::Mobius)
            ]
        );
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
