//! The selection a pressed button makes, which scrolls the history on while it is dragged beyond the lines.

use std::ptr::NonNull;

use block2::RcBlock;
use ide_terminal::{Point, Scroll};
use objc2::DefinedClass;
use objc2::rc::Weak;
use objc2_foundation::NSTimer;

use crate::held::mouse::Selecting;
use crate::held::mouse::model::{Spot, scroll_on};
use crate::view::TerminalView;
use ide_ui_common::util::guarded;

/// How often a selection dragged beyond the top or bottom scrolls on.
const AUTOSCROLL: f64 = 0.05;

impl Selecting {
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
