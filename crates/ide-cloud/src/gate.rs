//! When the next request may go to CloudKit, after it asked to wait or the network was gone: requests until then are
//! held back instead of failing again at once, and polls that skip a round while one is under way slow down with them.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long CloudKit is left alone after it said it is busy without saying for how long.
const BUSY_WAIT: Duration = Duration::from_secs(5);
/// How long requests wait after the first failure for want of a network; each further one doubles it.
const OFFLINE_FIRST: Duration = Duration::from_millis(500);
/// The longest wait for the network, so a network that returns is used within seconds.
const OFFLINE_MOST: Duration = Duration::from_secs(15);
/// The longest wait a server may ask for that is honoured, so a wrong value does not stop the link for good.
const WAIT_MOST: Duration = Duration::from_secs(300);

/// What a failed request means for the next ones.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Failure {
    /// The server is busy or limits the rate, and asks to wait this many seconds, if it says.
    Busy(Option<f64>),
    /// There is no network, or it failed; the seconds the error asks to wait, if it says.
    Offline(Option<f64>),
    /// Something that waiting does not mend.
    Other,
}

impl Failure {
    /// The failure that CloudKit error code `code` with the retry-after time `after` in seconds is.
    pub(crate) fn of(code: isize, after: Option<f64>) -> Failure {
        match code {
            // CKErrorServiceUnavailable, CKErrorRequestRateLimited, CKErrorZoneBusy
            6 | 7 | 23 => Failure::Busy(after),
            // CKErrorNetworkUnavailable, CKErrorNetworkFailure
            3 | 4 => Failure::Offline(after),
            _ if after.is_some() => Failure::Busy(after),
            _ => Failure::Other,
        }
    }

    /// The more pressing of two failures of one request, such as those of the items of a partial failure.
    pub(crate) fn or(self, other: Failure) -> Failure {
        let wait = |failure: Failure| match failure {
            Failure::Busy(after) | Failure::Offline(after) => Some(after.unwrap_or(0.0)),
            Failure::Other => None,
        };
        if wait(other) > wait(self) { other } else { self }
    }
}

/// The time before which requests wait.
#[derive(Debug, Default)]
pub(crate) struct Gate(Mutex<Hold>);

#[derive(Debug, Default)]
struct Hold {
    until: Option<Instant>,
    /// Failures for want of a network since the last request that went through.
    offline: u32,
}

impl Gate {
    /// How long a request made at `now` waits.
    pub(crate) fn wait(&self, now: Instant) -> Duration {
        let hold = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        hold.until
            .map_or(Duration::ZERO, |until| until.saturating_duration_since(now))
    }

    /// Notes how a request ended at `now`: `None` when it went through.
    pub(crate) fn ended(&self, failure: Option<Failure>, now: Instant) {
        let mut hold = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let seconds = |after: f64| Duration::try_from_secs_f64(after).unwrap_or(WAIT_MOST);
        let wait = match failure {
            None => {
                hold.offline = 0;
                return;
            }
            Some(Failure::Other) => return,
            Some(Failure::Busy(after)) => after.map_or(BUSY_WAIT, seconds),
            Some(Failure::Offline(after)) => {
                hold.offline = hold.offline.saturating_add(1);
                let doubled = OFFLINE_FIRST.saturating_mul(1 << hold.offline.saturating_sub(1).min(16));
                after.map_or(doubled.min(OFFLINE_MOST), seconds)
            }
        };
        let until = now + wait.min(WAIT_MOST);
        hold.until = Some(hold.until.map_or(until, |earlier| earlier.max(until)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_wait_as_long_as_cloudkit_asks_and_longer_each_time_the_network_is_gone() {
        let (gate, now) = (Gate::default(), Instant::now());
        assert_eq!(gate.wait(now), Duration::ZERO);
        gate.ended(Some(Failure::of(7, Some(3.0))), now);
        assert_eq!(gate.wait(now), Duration::from_secs(3));
        gate.ended(Some(Failure::of(23, None)), now);
        assert_eq!(gate.wait(now), BUSY_WAIT);
        let later = now + BUSY_WAIT;
        assert_eq!(gate.wait(later), Duration::ZERO);
        gate.ended(Some(Failure::of(3, None)), later);
        assert_eq!(gate.wait(later), OFFLINE_FIRST);
        gate.ended(Some(Failure::of(4, None)), later);
        assert_eq!(gate.wait(later), OFFLINE_FIRST * 2);
        for _ in 0..40 {
            gate.ended(Some(Failure::of(4, None)), later);
        }
        assert_eq!(gate.wait(later), OFFLINE_MOST);
        gate.ended(None, later);
        let after = later + OFFLINE_MOST;
        gate.ended(Some(Failure::of(3, None)), after);
        assert_eq!(gate.wait(after), OFFLINE_FIRST);
        gate.ended(Some(Failure::of(6, Some(1e9))), after);
        assert_eq!(gate.wait(after), WAIT_MOST);
        gate.ended(Some(Failure::Other), after + WAIT_MOST);
        assert_eq!(gate.wait(after + WAIT_MOST), Duration::ZERO);
    }

    #[test]
    fn failures_tell_how_long_to_wait() {
        assert_eq!(Failure::of(11, None), Failure::Other);
        assert_eq!(Failure::of(11, Some(2.0)), Failure::Busy(Some(2.0)));
        assert_eq!(Failure::of(4, Some(1.0)), Failure::Offline(Some(1.0)));
        assert_eq!(
            Failure::Other.or(Failure::Busy(None)).or(Failure::Offline(Some(4.0))),
            Failure::Offline(Some(4.0))
        );
        assert_eq!(Failure::Busy(Some(9.0)).or(Failure::Other), Failure::Busy(Some(9.0)));
    }
}
