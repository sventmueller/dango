//! When a bell rings and how.

use std::cell::Cell;
use std::time::{Duration, Instant};

pub(crate) const FLASH: Duration = Duration::from_millis(140);
/// Bells closer than this ring once.
const GAP: Duration = Duration::from_millis(250);

/// When the bell of a view rang last and how long it flashes.
#[derive(Default)]
pub(crate) struct Bell {
    last: Cell<Option<Instant>>,
    flash_until: Cell<Option<Instant>>,
}

/// What a bell does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ring {
    /// It came too soon after the last one.
    Ignore,
    /// The system sound, for a view out of sight or a user who wants less motion.
    Beep,
    /// The view flashes for [`FLASH`].
    Flash,
}

impl Bell {
    /// What a bell at `now` does in a view that is `visible` or not.
    pub(crate) fn ring(&self, now: Instant, visible: bool, reduce_motion: bool) -> Ring {
        if self.last.get().is_some_and(|last| now - last < GAP) {
            return Ring::Ignore;
        }
        self.last.set(Some(now));
        if !visible || reduce_motion {
            return Ring::Beep;
        }
        self.flash_until.set(Some(now + FLASH));
        Ring::Flash
    }

    pub(crate) fn flashing(&self, now: Instant) -> bool {
        self.flash_until.get().is_some_and(|until| now < until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bells_close_together_ring_once_and_out_of_sight_they_beep() {
        let bell = Bell::default();
        let now = Instant::now();
        assert_eq!(bell.ring(now, true, false), Ring::Flash);
        assert!(bell.flashing(now));
        assert!(!bell.flashing(now + FLASH));
        assert_eq!(bell.ring(now + Duration::from_millis(100), true, false), Ring::Ignore);
        assert_eq!(bell.ring(now + Duration::from_millis(300), false, false), Ring::Beep);
        assert_eq!(bell.ring(now + Duration::from_millis(600), true, true), Ring::Beep);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
