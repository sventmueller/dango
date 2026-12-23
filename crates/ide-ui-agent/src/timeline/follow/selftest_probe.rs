//! The self-test's hooks of `follow.rs`.

use super::{Screen, end_of};

impl Screen {
    /// Whether no glide is on its way, and the view is at the end while it follows it.
    pub(in crate::timeline) fn at_rest(&self) -> bool {
        let gliding = self.glide.link.borrow().as_ref().is_some_and(|link| !link.isPaused());
        !gliding && (!self.follows() || (end_of(&self.scroll) - self.bounds().origin.y).abs() < 0.5)
    }

    /// Whether the view shows the end of the timeline.
    pub(in crate::timeline) fn is_at_bottom(&self) -> bool {
        let clip = self.bounds();
        clip.origin.y + clip.size.height >= self.table.frame().size.height - 40.0
    }
}
