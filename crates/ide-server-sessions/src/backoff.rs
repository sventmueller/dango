//! The pauses between the attempts to reach a server that stays away, which grow while its connections keep ending soon
//! (E425).

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// The first pause before a lost server is looked for again, and the longest.
const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);
/// How long a connection must stay up before its next drop starts the pauses from the shortest.
const STEADY: Duration = Duration::from_secs(60);
/// The same for one that ended while a session on it was still to be joined, as joining it may be what ends it (E471).
const STEADY_JOINING: Duration = Duration::from_secs(600);

/// The pauses between the attempts to reach a server again: doubling from a second up to a minute.
#[derive(Debug, Default)]
pub struct Backoff {
    attempts: u32,
}

impl Backoff {
    /// The pauses after a connection that stayed up for `up` and ended while sessions on it were still `joining` or
    /// not: they grow on while it keeps ending soon (E425).
    pub fn after(self, up: Duration, joining: bool) -> Backoff {
        let steady = if joining { STEADY_JOINING } else { STEADY };
        if up < steady { self } else { Backoff::default() }
    }

    /// Whether nothing failed since the pauses began anew.
    pub(super) fn is_unused(&self) -> bool {
        self.attempts == 0
    }

    /// The pause before the next attempt.
    pub fn next_pause(&mut self) -> Duration {
        let pause = FIRST
            .checked_mul(1 << self.attempts.min(16))
            .map_or(LONGEST, |pause| pause.min(LONGEST));
        self.attempts = self.attempts.saturating_add(1);
        pause
    }
}

/// When the server is looked for again after its connection ended.
#[derive(Default)]
pub struct Reconnects {
    /// When the connection was made.
    since: Cell<Option<Instant>>,
    backoff: RefCell<Backoff>,
    /// The generation whose pause runs.
    pausing: Cell<Option<u64>>,
}

impl Reconnects {
    /// The connection was made now.
    pub fn connected(&self) {
        self.since.set(Some(Instant::now()));
    }

    /// Another look cuts the pause that runs short.
    pub fn cut_short(&self) {
        self.pausing.set(None);
    }

    /// Whether a pause runs.
    pub fn is_pausing(&self) -> bool {
        self.pausing.get().is_some()
    }

    /// The pause after the connection before `generation` ended, while a session on it was still `joining` or not.
    pub fn pause(&self, generation: u64, joining: bool) -> Duration {
        let up = self.since.take().map_or(Duration::ZERO, |since| since.elapsed());
        self.pausing.set(Some(generation));
        let mut backoff = self.backoff.take().after(up, joining);
        let pause = backoff.next_pause();
        self.backoff.replace(backoff);
        pause
    }

    /// Whether the pause of `generation` ended without another look cutting it short.
    pub fn is_due(&self, generation: u64) -> bool {
        let due = self.pausing.get() == Some(generation);
        if due {
            self.pausing.set(None);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pause_doubles_from_a_second_up_to_a_minute() {
        let mut backoff = Backoff::default();
        let pauses: Vec<u64> = (0..9).map(|_| backoff.next_pause().as_secs()).collect();
        assert_eq!(pauses, vec![1, 2, 4, 8, 16, 32, 60, 60, 60]);
        for _ in 0..100 {
            backoff.next_pause();
        }
        assert_eq!(backoff.next_pause(), LONGEST, "no overflow after many attempts");
    }

    #[test]
    fn the_pauses_grow_on_while_the_connection_keeps_dropping_soon() {
        let mut backoff = Backoff::default();
        backoff.next_pause();
        backoff.next_pause();
        let mut soon = backoff.after(Duration::from_secs(5), false);
        assert_eq!(soon.next_pause(), Duration::from_secs(4), "grown on");
        let mut joining = soon.after(STEADY, true);
        assert_eq!(
            joining.next_pause(),
            Duration::from_secs(8),
            "a thread that takes a minute may be what ends it (E471)"
        );
        let mut steady = joining.after(STEADY, false);
        assert_eq!(
            steady.next_pause(),
            Duration::from_secs(1),
            "from the shortest after a while up"
        );
        steady.next_pause();
        assert_eq!(steady.after(STEADY_JOINING, true).next_pause(), Duration::from_secs(1));
    }

    #[test]
    fn the_server_is_looked_for_further_apart_while_its_connections_keep_ending_soon() {
        let reconnects = Reconnects::default();
        let pauses: Vec<u64> = (0..3)
            .map(|generation| {
                reconnects.connected();
                let pause = reconnects.pause(generation, false).as_secs();
                assert!(reconnects.is_due(generation));
                pause
            })
            .collect();
        assert_eq!(pauses, [1, 2, 4], "a new connection alone does not start them anew");
        reconnects.pause(4, false);
        reconnects.cut_short();
        assert!(!reconnects.is_due(4), "a look the user asked for cut it short");
        reconnects.pause(5, false);
        assert!(!reconnects.is_due(4) && reconnects.is_due(5));
    }
}
