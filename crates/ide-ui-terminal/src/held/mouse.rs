//! The mouse in a terminal view: the selection a pressed button makes, what a program was told and where the pointer is.

pub(crate) mod model;

use std::cell::{Cell, RefCell};

use ide_terminal::{CellSide, Point};
use objc2::rc::Retained;
use objc2_foundation::{NSPoint, NSTimer};

use self::model::{Drag, Lookups, Told, Wheel};

/// The mouse in a terminal view.
#[derive(Default)]
pub(crate) struct MouseState {
    pub(crate) selecting: Selecting,
    pub(crate) told: Told,
    pub(crate) wheel: Wheel,
    pub(crate) pointer: Pointer,
}

impl MouseState {
    /// Whether a button is held in the view, for a selection or for the program.
    pub(crate) fn held(&self) -> bool {
        self.selecting.active() || self.told.held().is_some()
    }

    /// Ends what runs on its own, as the view goes.
    pub(crate) fn stop(&self) {
        self.selecting.stop_scrolling();
    }
}

/// The selection a pressed button makes.
#[derive(Default)]
pub(crate) struct Selecting {
    pub(crate) drag: Cell<Option<Drag>>,
    /// How far beyond the lines the dragging pointer is, above when negative, and its column.
    pub(crate) beyond: Cell<Option<(f64, usize, CellSide)>>,
    /// Scrolls while the pointer is beyond the top or bottom.
    pub(crate) timer: RefCell<Option<Retained<NSTimer>>>,
}

impl Selecting {
    pub(crate) fn active(&self) -> bool {
        self.drag.get().is_some()
    }

    pub(crate) fn begin(&self, drag: Drag) {
        self.drag.set(Some(drag));
    }

    /// The button came up; the selection it made, if it made one.
    pub(crate) fn end(&self) -> Option<Drag> {
        self.stop_scrolling();
        self.drag.take()
    }

    pub(crate) fn stop_scrolling(&self) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.invalidate();
        }
    }
}

/// The pointer over the view.
#[derive(Default)]
pub(crate) struct Pointer {
    /// The cell under the pointer while ⌘ is held, and whether a link or file is there.
    pub(crate) hover: Cell<Option<(Point, bool)>>,
    pub(crate) files: Lookups,
    /// Where the pointer was last seen, in the window's coordinates.
    pub(crate) seen: Cell<Option<NSPoint>>,
    /// The pointing hand shows rather than the I-beam.
    pub(crate) hand: Cell<bool>,
}
