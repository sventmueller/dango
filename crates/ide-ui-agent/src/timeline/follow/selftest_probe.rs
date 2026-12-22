//! The self-test's hooks of `follow.rs`.

use super::super::Timeline;
use super::end_of;

impl Timeline {
    /// Whether the timeline stands still: no height correction or glide pending, and at its end while it follows it.
    pub(crate) fn at_rest(&self) -> bool {
        let gliding = self.glide.link.borrow().as_ref().is_some_and(|link| !link.isPaused());
        let y = self.scroll.contentView().bounds().origin.y;
        !self.deferred.get()
            && self.corrections.borrow().is_empty()
            && !gliding
            && (!self.follows() || (end_of(&self.scroll) - y).abs() < 0.5)
    }

    /// Whether the view shows the end of the timeline.
    pub(crate) fn is_at_bottom(&self) -> bool {
        let clip = self.scroll.contentView().bounds();
        let height = self
            .scroll
            .documentView()
            .map_or(0.0, |table| table.frame().size.height);
        clip.origin.y + clip.size.height >= height - 40.0
    }
}
