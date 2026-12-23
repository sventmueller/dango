//! The selection a pressed button makes, which scrolls the history on while it is dragged beyond the lines.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use block2::RcBlock;
use ide_terminal::{CellSide, Point, Scroll};
use objc2::DefinedClass;
use objc2::rc::{Retained, Weak};
use objc2_foundation::NSTimer;

use super::model::{Drag, Spot, scroll_on};
use crate::view::TerminalView;
use ide_ui_common::util::guarded;

/// How often a selection dragged beyond the top or bottom scrolls on.
const AUTOSCROLL: f64 = 0.05;

#[derive(Default)]
pub(super) struct Selecting {
    drag: Cell<Option<Drag>>,
    /// How far beyond the lines the dragging pointer is, above when negative, and its column.
    beyond: Cell<Option<(f64, usize, CellSide)>>,
    /// Scrolls while the pointer is beyond the top or bottom.
    timer: RefCell<Option<Retained<NSTimer>>>,
}

impl Selecting {
    pub(super) fn active(&self) -> bool {
        self.drag.get().is_some()
    }

    pub(super) fn begin(&self, drag: Drag) {
        self.drag.set(Some(drag));
    }

    /// The button came up; the selection it made, if it made one.
    pub(super) fn end(&self) -> Option<Drag> {
        self.stop_scrolling();
        self.drag.take()
    }

    pub(super) fn stop_scrolling(&self) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.invalidate();
        }
    }

    /// Takes the selection to `spot`.
    pub(super) fn reach(&self, view: &TerminalView, spot: Spot) {
        let Some(mut drag) = self.drag.get() else { return };
        self.beyond.set(Some((spot.beyond, spot.point.column, spot.side)));
        if spot.beyond == 0.0 {
            self.stop_scrolling();
        } else {
            self.start_scrolling(view);
        }
        if !drag.reach(spot) {
            return;
        }
        view.with_session(|session| {
            if !drag.started {
                session.select(drag.kind, drag.origin, drag.side);
                drag.started = true;
            }
            session.extend_selection(spot.point, spot.side);
        });
        self.drag.set(Some(drag));
        view.ivars().screen.refresh_interactive(view);
    }

    fn start_scrolling(&self, view: &TerminalView) {
        let mut timer = self.timer.borrow_mut();
        if timer.is_some() {
            return;
        }
        let view = Weak::from(view);
        let block = RcBlock::new(move |_: NonNull<NSTimer>| {
            guarded((), || {
                if let Some(view) = view.load() {
                    view.ivars().mouse.selecting.scroll(&view);
                }
            });
        });
        // SAFETY: The block holds the view weakly; the main run loop fires the timer on the main thread.
        *timer = Some(unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(AUTOSCROLL, true, &block) });
    }

    /// Scrolls the history under the selection.
    fn scroll(&self, view: &TerminalView) {
        let size = view.ivars().grid.size();
        let (Some((beyond, column, side)), Some(size), true) = (self.beyond.get(), size, self.active()) else {
            return self.stop_scrolling();
        };
        let Some((lines, line)) = scroll_on(beyond, view.metrics().cell_height, size.lines) else {
            return self.stop_scrolling();
        };
        view.with_session(|session| {
            session.scroll(Scroll::Lines(lines));
            session.extend_selection(Point { line, column }, side);
        });
        view.ivars().screen.refresh_interactive(view);
    }
}
