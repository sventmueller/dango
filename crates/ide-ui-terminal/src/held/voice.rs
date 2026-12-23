//! When VoiceOver heard of a terminal view's new output last.

use std::cell::Cell;
use std::time::{Duration, Instant};

/// VoiceOver hears of new output at most this often.
const ANNOUNCE_GAP: Duration = Duration::from_millis(500);

/// What VoiceOver reads of a terminal view, and when it heard of new output last.
#[derive(Default)]
pub(crate) struct Voice {
    announced: Cell<Option<Instant>>,
}

impl Voice {
    /// Whether VoiceOver hears of the output at `now`: while the view is `focused`, at most every `ANNOUNCE_GAP`.
    pub(crate) fn due(&self, now: Instant, focused: bool) -> bool {
        if !focused || self.announced.get().is_some_and(|last| now - last < ANNOUNCE_GAP) {
            return false;
        }
        self.announced.set(Some(now));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voiceover_hears_of_output_only_with_the_focus_and_not_too_often() {
        let voice = Voice::default();
        let now = Instant::now();
        assert!(!voice.due(now, false));
        assert!(voice.due(now, true));
        assert!(!voice.due(now + Duration::from_millis(200), true));
        assert!(voice.due(now + Duration::from_millis(600), true));
    }
}
