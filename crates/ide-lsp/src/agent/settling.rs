//! How far a server is with the work it begins with.

use std::time::{Duration, Instant};

/// How long a server that just started must report no work before what it began with counts as done; servers pause for
/// a moment between fetching, building and indexing.
const PAUSE: Duration = Duration::from_secs(1);

/// How far a server is with the work it begins with, such as indexing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Settling {
    #[default]
    Busy,
    /// It reports no work since then.
    Idle(Instant),
    /// It is done; what it reports later, such as checking after a save, keeps no request waiting.
    Done,
}

impl Settling {
    /// How far it is at `now`, `busy` or not, which takes a second look after it fell idle.
    #[must_use]
    pub fn next(self, busy: bool, now: Instant) -> Settling {
        match self {
            Settling::Done => Settling::Done,
            _ if busy => Settling::Busy,
            Settling::Busy => Settling::Idle(now),
            Settling::Idle(since) if now.saturating_duration_since(since) >= PAUSE => Settling::Done,
            Settling::Idle(since) => Settling::Idle(since),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_done_only_after_a_pause_without_work() {
        let start = Instant::now();
        let idle = Settling::default().next(false, start);
        assert_eq!(idle, Settling::Idle(start));
        assert_eq!(idle.next(false, start + PAUSE / 2), idle);
        assert_eq!(idle.next(true, start + PAUSE), Settling::Busy, "it went on");
        assert_eq!(idle.next(false, start + PAUSE), Settling::Done);
        assert_eq!(
            Settling::Done.next(true, start),
            Settling::Done,
            "what comes later counts for nothing"
        );
    }
}
