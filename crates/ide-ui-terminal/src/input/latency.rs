//! How long a key takes to show, as Instruments sees it: one interval per frame, from the first key after the frame
//! before.

use std::cell::RefCell;

use ide_core::signpost::Interval;

#[derive(Default)]
pub(crate) struct Latency {
    /// From the first key since the last snapshot of the screen.
    typed: RefCell<Option<Interval>>,
    /// That interval once the snapshot is taken, until its frame is drawn.
    taken: RefCell<Option<Interval>>,
}

impl Latency {
    pub(crate) fn key_pressed(&self) {
        let mut typed = self.typed.borrow_mut();
        if typed.is_none() {
            *typed = ide_core::signpost::begin(ide_core::signpost::name!("term-key"));
        }
    }

    /// A snapshot was taken since the first key: its interval runs on until that frame is drawn.
    pub(crate) fn frame_taken(&self) {
        if let Some(typed) = self.typed.borrow_mut().take() {
            *self.taken.borrow_mut() = Some(typed);
        }
    }

    /// The frame with the keys was drawn.
    pub(crate) fn frame_drawn(&self) {
        drop(self.taken.borrow_mut().take());
    }

    /// A frame came that the render thread draws on its own.
    pub(crate) fn frame_published(&self) {
        drop(self.typed.borrow_mut().take());
    }
}
