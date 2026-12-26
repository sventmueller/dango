//! The thread records due for the iPhone, gathered into one request (E278): one request is under way at a time, the
//! next follows at most every [`GAP`], and each takes the sessions waiting longest up to CloudKit's limits of a request.

use std::time::{Duration, Instant};

/// The shortest time between two requests.
pub(crate) const GAP: Duration = Duration::from_millis(500);
/// The most records one request saves; CloudKit refuses more than 400.
const MOST_RECORDS: usize = 400;
/// The most bytes one request saves, below CloudKit's 2 MB per request.
const MOST_BYTES: usize = 1_500_000;

/// One session's records to save, the tail and maybe the whole thread, which go in the same request.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Due {
    pub(crate) session: String,
    pub(crate) revision: u64,
    /// Record name and JSON.
    pub(crate) records: Vec<(String, String)>,
    /// An iPhone looks at it or it waits for the user.
    pub(crate) urgent: bool,
}

impl Due {
    fn bytes(&self) -> usize {
        self.records.iter().map(|(_, json)| json.len()).sum()
    }
}

/// The records due and the request under way.
#[derive(Debug, Default)]
pub(crate) struct Batch {
    due: Vec<Due>,
    sending: bool,
    last: Option<Instant>,
}

impl Batch {
    /// Adds `due`, replacing what was due of its session.
    pub(crate) fn push(&mut self, due: Due) {
        match self.due.iter_mut().find(|kept| kept.session == due.session) {
            Some(kept) => *kept = due,
            None => self.due.push(due),
        }
    }

    /// How long from `now` until the next request may go, `None` when none is due or one is under way.
    pub(crate) fn wait(&self, now: Instant) -> Option<Duration> {
        if self.sending || self.due.is_empty() {
            return None;
        }
        Some(
            self.last
                .map_or(Duration::ZERO, |last| (last + GAP).saturating_duration_since(now)),
        )
    }

    /// The next request's records at `now`, urgent sessions first and then those due longest, if one may go.
    pub(crate) fn take(&mut self, now: Instant) -> Option<Vec<Due>> {
        if !self.wait(now)?.is_zero() {
            return None;
        }
        self.due.sort_by_key(|due| !due.urgent);
        let (mut records, mut bytes, mut taken) = (0, 0, 0);
        for due in &self.due {
            let (more_records, more_bytes) = (records + due.records.len(), bytes + due.bytes());
            if taken > 0 && (more_records > MOST_RECORDS || more_bytes > MOST_BYTES) {
                break;
            }
            (records, bytes, taken) = (more_records, more_bytes, taken + 1);
        }
        self.sending = true;
        self.last = Some(now);
        Some(self.due.drain(..taken).collect())
    }

    /// The request under way ended.
    pub(crate) fn sent(&mut self) {
        self.sending = false;
    }

    /// Drops what is due of `session`, as of a thread that closed.
    pub(crate) fn forget(&mut self, session: &str) {
        self.due.retain(|due| due.session != session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::viewers::Want;

    fn due(session: &str, bytes: usize, urgent: bool) -> Due {
        Due {
            session: session.into(),
            revision: 1,
            records: vec![(format!("tail-{session}"), "x".repeat(bytes))],
            urgent,
        }
    }

    #[test]
    fn one_request_at_a_time_and_at_most_every_gap() {
        let start = Instant::now();
        let mut batch = Batch::default();
        batch.push(due("a", 10, false));
        batch.push(due("b", 10, false));
        assert_eq!(batch.take(start).map(|taken| taken.len()), Some(2));
        batch.push(due("c", 10, false));
        assert!(batch.take(start + GAP).is_none(), "one is under way");
        batch.sent();
        assert!(batch.take(start + GAP / 2).is_none(), "too soon after the last");
        assert_eq!(batch.take(start + GAP).map(|taken| taken.len()), Some(1));
    }

    #[test]
    fn a_newer_write_of_a_session_replaces_the_one_due() {
        let mut batch = Batch::default();
        batch.push(due("a", 10, false));
        batch.push(Due {
            revision: 2,
            ..due("a", 20, false)
        });
        let taken = batch.take(Instant::now()).unwrap_or_default();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].revision, 2);
    }

    #[test]
    fn urgent_sessions_go_first_and_a_request_keeps_to_cloudkits_limits() {
        let mut batch = Batch::default();
        for n in 0..3 {
            batch.push(due(&format!("big{n}"), 700_000, false));
        }
        batch.push(due("watched", 1_000, true));
        let taken = batch.take(Instant::now()).unwrap_or_default();
        assert_eq!(taken[0].session, "watched");
        assert_eq!(taken.len(), 3, "two of the large ones fit beside it");
    }

    /// Runs `agents` agents that each change their thread every second for a minute, with what the iPhones `want`; a
    /// request takes 300 ms. Gives the requests and the bytes sent.
    fn simulate(agents: usize, want: &Want) -> (usize, usize) {
        let start = Instant::now();
        let mut batch = Batch::default();
        let (mut requests, mut bytes) = (0, 0);
        let mut under_way: Option<Instant> = None;
        for tick in 0..600u32 {
            let now = start + Duration::from_millis(u64::from(tick) * 100);
            if tick % 10 == 0 {
                for agent in 0..agents {
                    let session = format!("m-1.{agent}");
                    if want.includes(&session) {
                        batch.push(due(&session, 4_000, false));
                    }
                }
            }
            if under_way.is_some_and(|until| now >= until) {
                batch.sent();
                under_way = None;
            }
            if let Some(taken) = batch.take(now) {
                requests += 1;
                bytes += taken.iter().map(Due::bytes).sum::<usize>();
                under_way = Some(now + Duration::from_millis(300));
            }
        }
        (requests, bytes)
    }

    #[test]
    fn the_requests_stay_bounded_however_many_agents_run() {
        let watched: Want = Want::Only(["m-1.0".to_owned(), "m-1.1".to_owned()].into());
        for agents in [10, 100, 500] {
            assert_eq!(simulate(agents, &Want::Nothing), (0, 0), "{agents} agents, no iPhone");
            let (requests, bytes) = simulate(agents, &watched);
            assert!(
                requests <= 60,
                "{agents} agents, two watched: {requests} requests a minute"
            );
            assert!(bytes <= 2 * 4_000 * 60, "{agents} agents, two watched: {bytes} bytes");
            let (requests, _) = simulate(agents, &Want::All);
            assert!(
                requests <= 120,
                "{agents} agents, an older iPhone: {requests} requests a minute"
            );
        }
    }
}
