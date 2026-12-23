//! The camera a window puts over a terminal view's own.

use std::cell::Cell;

use ide_terminal::ratty::{Camera, CameraKind};

/// How the window shows a terminal view in 3D, whatever the program's camera says (F224).
#[derive(Default)]
pub(crate) struct View3d {
    pub(crate) kind: Cell<Option<CameraKind>>,
}

impl View3d {
    /// The camera the window puts over the program's.
    pub(crate) fn camera(&self) -> Option<Camera> {
        self.kind.get().map(|kind| Camera {
            kind,
            ..Camera::default()
        })
    }
}
