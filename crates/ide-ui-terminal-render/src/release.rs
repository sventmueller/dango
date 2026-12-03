//! Graphics memory a surface keeps for a feature only while its frames use it (images, objects, the 3D view): once
//! they went without it for `GRACE`, its textures and buffers go, so switching it back and forth within a few seconds
//! does not make them anew each time.

use std::time::{Duration, Instant};

/// How long a surface's frames go without a feature before what it keeps for it goes.
pub(crate) const GRACE: Duration = Duration::from_secs(5);

/// Since when a surface's frames go without a feature.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unused(Option<Instant>);

impl Unused {
    /// A frame drawn at `now` used the feature or not; whether it was the first without it.
    pub(crate) fn frame(&mut self, used: bool, now: Instant) -> bool {
        if used {
            self.0 = None;
            return false;
        }
        if self.0.is_some() {
            return false;
        }
        self.0 = Some(now);
        true
    }

    /// The frames went without the feature for `GRACE` by `now`.
    pub(crate) fn expired(&self, now: Instant) -> bool {
        self.0
            .is_some_and(|since| now.saturating_duration_since(since) >= GRACE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feature_counts_as_unused_from_the_first_frame_without_it_until_one_uses_it_again() {
        let start = Instant::now();
        let mut unused = Unused::default();
        assert!(!unused.frame(true, start));
        assert!(!unused.expired(start + GRACE * 2), "in use");
        assert!(unused.frame(false, start), "the first frame without it");
        assert!(!unused.frame(false, start + GRACE / 2), "only the first counts");
        assert!(!unused.expired(start + GRACE / 2));
        assert!(unused.expired(start + GRACE));
        assert!(!unused.frame(true, start + GRACE));
        assert!(!unused.expired(start + GRACE * 3), "used again");
    }
}
