//! The frame a terminal view shows, and what brings up the next one and blinks its cursor.

pub(crate) mod blink;
pub(crate) mod model;

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use ide_terminal::Snapshot;
use ide_ui_common::util::FlagGuard;
use objc2::rc::Retained;
use objc2_quartz_core::CADisplayLink;

use self::blink::Blink;
use self::model::Frames;

/// The frame a terminal view shows, and what brings up the next one and blinks its cursor.
#[derive(Default)]
pub(crate) struct Screen {
    /// The frame the view reads what it shows from, such as links and VoiceOver's text.
    pub(crate) shown: RefCell<Option<Arc<Snapshot>>>,
    pub(crate) frames: Frames,
    /// The session's redraw event is re-armed a display frame after the last one, not at once.
    pub(crate) rearm_pending: Cell<bool>,
    /// Takes the snapshots of output that came within a frame of the last, paused while none waits.
    pub(crate) link: RefCell<Option<Retained<CADisplayLink>>>,
    pub(crate) blink: Blink,
    /// The view is drawing a picture of itself, which only Core Graphics can.
    pub(crate) picturing: Cell<bool>,
}

impl Screen {
    pub(crate) fn snapshot(&self) -> Option<Arc<Snapshot>> {
        self.shown.borrow().clone()
    }

    /// Lets go of the frame, as the view parks its renderer; it takes a new one once it shows again.
    pub(crate) fn forget(&self) {
        self.shown.borrow_mut().take();
        self.frames.fall_behind();
    }

    /// The view draws a picture of itself with Core Graphics until the guard drops.
    pub(crate) fn picture(&self) -> FlagGuard<'_> {
        FlagGuard::raise(&self.picturing)
    }

    pub(crate) fn picturing(&self) -> bool {
        self.picturing.get()
    }

    pub(crate) fn stop(&self) {
        self.blink.stop();
        // The run loop keeps a link, and with it its target, until it is invalidated.
        if let Some(link) = self.link.borrow_mut().take() {
            link.invalidate();
        }
    }

    /// The view left its window, where nothing of it shows.
    pub(crate) fn left_window(&self) {
        self.blink.stop();
        self.pause_frames();
    }

    pub(crate) fn pause_frames(&self) {
        if let Some(link) = self.link.borrow().as_ref() {
            link.setPaused(true);
        }
    }

    /// Shows the cursor from the next drawing on, wherever its blinking was.
    pub(crate) fn show_cursor(&self) {
        self.blink.show();
    }
}
