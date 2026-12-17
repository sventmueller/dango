//! The self-test's hooks of `follow.rs`.

use super::super::Timeline;
use super::end_of;

impl Timeline {
    /// Whether the timeline stands still: no height correction or glide pending, and at its end while it follows it.
    pub fn at_rest(&self) -> bool {
        let gliding = self.glide.link.borrow().as_ref().is_some_and(|link| !link.isPaused());
        let y = self.scroll.contentView().bounds().origin.y;
        !self.deferred.get()
            && self.corrections.borrow().is_empty()
            && !gliding
            && (!self.follows() || (end_of(&self.scroll) - y).abs() < 0.5)
    }
}
