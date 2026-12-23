//! The blinking of a terminal view's cursor.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_foundation::{NSDate, NSTimer};

use ide_ui_common::util::guarded;

/// How long the cursor shows and hides while it blinks, in seconds.
const BLINK: f64 = 0.53;

/// Whether the cursor shows, and the timer that changes it, which runs only while the cursor blinks.
#[derive(Default)]
pub(crate) struct Blink {
    off: Cell<bool>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

impl Blink {
    pub(crate) fn shows(&self) -> bool {
        !self.off.get()
    }

    /// Shows the cursor; whether it was hidden.
    pub(crate) fn show(&self) -> bool {
        self.off.replace(false)
    }

    /// Hides a cursor that shows and shows one that is hidden.
    pub(crate) fn turn(&self) {
        self.off.set(!self.off.get());
    }

    /// Stops the timer and leaves the cursor as it is.
    pub(crate) fn stop(&self) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.invalidate();
        }
    }

    /// Keeps the cursor as it is for a full blink from now on.
    pub(crate) fn hold(&self) {
        if let Some(timer) = self.timer.borrow().as_ref() {
            timer.setFireDate(&NSDate::dateWithTimeIntervalSinceNow(BLINK));
        }
    }

    /// Runs `tick` at every blink while `blinking`; a cursor that stops blinking shows.
    pub(crate) fn follow(&self, blinking: bool, tick: impl FnOnce() -> Box<dyn Fn()>) {
        let mut timer = self.timer.borrow_mut();
        if !blinking {
            if let Some(timer) = timer.take() {
                timer.invalidate();
                self.off.set(false);
            }
        } else if timer.is_none() {
            let tick = tick();
            let block = RcBlock::new(move |_: NonNull<NSTimer>| guarded((), &tick));
            // SAFETY: The block takes the timer as its one argument; the main run loop fires it on the main thread.
            *timer = Some(unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(BLINK, true, &block) });
        }
    }
}
