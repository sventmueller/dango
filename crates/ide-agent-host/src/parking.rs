//! When an idle Claude CLI is released while its conversation is kept, to be resumed with the next prompt: once it
//! could be released for [`PARK_AFTER`] without a break, as checked every [`CHECK_AFTER`].

use std::time::{Duration, Instant};

/// How often a session is looked at for whether it could be released.
pub const CHECK_AFTER: Duration = Duration::from_secs(30);

/// How long a session must have been releasable before it is.
pub const PARK_AFTER: Duration = Duration::from_secs(180);

/// Since when a session could be released without a break.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    since: Option<Instant>,
}

impl Quiet {
    /// A quiet that began at `since`, as a test or the self-test starts one in the past.
    pub fn since_then(since: Instant) -> Quiet {
        Quiet { since: Some(since) }
    }

    /// Takes in whether the session could be released `now`; the start of the quiet once it held long enough.
    pub fn observe(&mut self, releasable: bool, now: Instant) -> Option<Instant> {
        if !releasable {
            self.since = None;
            return None;
        }
        let since = *self.since.get_or_insert(now);
        (now.saturating_duration_since(since) >= PARK_AFTER).then_some(since)
    }

    /// The quiet starts anew, as when the session was seen or ended.
    pub fn reset(&mut self) {
        self.since = None;
    }

    /// Since when the session could be released, while it could.
    pub fn since(&self) -> Option<Instant> {
        self.since
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_releases_only_once_it_held_without_a_break() {
        let start = Instant::now();
        let mut quiet = Quiet::default();
        assert_eq!(quiet.observe(true, start), None);
        assert_eq!(quiet.observe(true, start + CHECK_AFTER), None);
        assert_eq!(quiet.observe(false, start + PARK_AFTER), None, "a break starts it anew");
        let again = start + PARK_AFTER + CHECK_AFTER;
        assert_eq!(quiet.observe(true, again), None);
        assert_eq!(quiet.observe(true, again + PARK_AFTER), Some(again));
    }
}
