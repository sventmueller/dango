//! What is known of whether the product answers on each Mac.

use std::collections::HashMap;

use ide_companion::ALIVE_FRESH_MS;

/// Every how many reads the shown list of workspaces is read again in full.
const LIST_EVERY: u32 = 3;

/// How far the last read of the Macs' times came.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Known {
    /// Nothing was read since the app came to the front.
    #[default]
    Nothing,
    Read,
    /// The last read failed, so a time that grew old says nothing of the Mac.
    Unread,
}

/// When the product last answered on each Mac, by the Mac's prefix.
#[derive(Debug, Default)]
pub(crate) struct Reach {
    seen: HashMap<String, f64>,
    known: Known,
    /// A read is on its way.
    reading: bool,
    /// Which Macs answered by the last read the screens were told of.
    told: Option<HashMap<String, bool>>,
}

impl Reach {
    /// The app came to the front: what was known may be old.
    pub(crate) fn front(&mut self) {
        self.known = Known::Nothing;
        self.reading = false;
        self.told = None;
    }

    /// Begins a read, unless one is on its way.
    pub(crate) fn begin(&mut self) -> bool {
        !std::mem::replace(&mut self.reading, true)
    }

    /// The read could not start, or iCloud did not answer it.
    pub(crate) fn failed(&mut self) {
        self.reading = false;
        if self.known == Known::Read {
            self.known = Known::Unread;
        }
    }

    /// Takes in the times `seen` that were read; whether a Mac began or stopped to answer since the last read.
    pub(crate) fn read(&mut self, seen: HashMap<String, f64>, now: f64) -> bool {
        self.reading = false;
        self.known = Known::Read;
        self.seen = seen;
        let fresh = (self.seen.iter())
            .map(|(prefix, &at)| (prefix.clone(), is_fresh(at, now)))
            .collect();
        if self.told.as_ref() == Some(&fresh) {
            return false;
        }
        self.told = Some(fresh);
        true
    }

    /// Whether the product answers on the Mac of `prefix`: `None` while that is not known, else whether it does and
    /// when it last did, if ever.
    pub(crate) fn answers(&self, prefix: &str, now: f64) -> Option<(bool, Option<f64>)> {
        let last = self.seen.get(prefix).copied();
        let fresh = last.is_some_and(|at| is_fresh(at, now));
        match self.known {
            Known::Read => Some((fresh, last)),
            Known::Unread if fresh => Some((true, last)),
            Known::Nothing | Known::Unread => None,
        }
    }
}

fn is_fresh(at: f64, now: f64) -> bool {
    now - at < ALIVE_FRESH_MS
}

/// Whether the list of workspaces is read again in full at read `tick`; at every one while a server only the direct
/// way leads to is `lost`, as nothing else tells that it is back.
pub(crate) fn rereads_list(tick: u32, lost: bool) -> bool {
    lost || tick.is_multiple_of(LIST_EVERY)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 10_000_000.0;
    const OLD: f64 = NOW - ALIVE_FRESH_MS;

    fn seen(times: &[(&str, f64)]) -> HashMap<String, f64> {
        times.iter().map(|&(prefix, at)| (prefix.to_owned(), at)).collect()
    }

    #[test]
    fn nothing_is_known_of_a_mac_before_the_first_read() {
        let mut reach = Reach::default();
        assert_eq!(reach.answers("a", NOW), None);
        reach.read(seen(&[("a", NOW), ("b", OLD)]), NOW);
        assert_eq!(reach.answers("a", NOW), Some((true, Some(NOW))));
        assert_eq!(reach.answers("b", NOW), Some((false, Some(OLD))));
        assert_eq!(reach.answers("c", NOW), Some((false, None)), "it never answered");
        reach.front();
        assert_eq!(reach.answers("a", NOW), None);
    }

    #[test]
    fn a_failed_read_does_not_make_a_mac_look_asleep() {
        let mut reach = Reach::default();
        reach.failed();
        assert_eq!(reach.answers("a", NOW), None);
        reach.read(seen(&[("a", NOW)]), NOW);
        reach.failed();
        assert_eq!(reach.answers("a", NOW + 1.0), Some((true, Some(NOW))));
        assert_eq!(
            reach.answers("a", NOW + ALIVE_FRESH_MS),
            None,
            "it may have answered since, which only iCloud knows"
        );
        reach.read(seen(&[("a", NOW)]), NOW + ALIVE_FRESH_MS);
        assert_eq!(reach.answers("a", NOW + ALIVE_FRESH_MS), Some((false, Some(NOW))));
    }

    #[test]
    fn the_screens_hear_only_of_a_mac_that_came_or_went() {
        let mut reach = Reach::default();
        assert!(reach.read(seen(&[("a", NOW)]), NOW));
        assert!(!reach.read(seen(&[("a", NOW + 5.0)]), NOW + 5.0));
        assert!(reach.read(seen(&[("a", NOW + 5.0)]), NOW + 5.0 + ALIVE_FRESH_MS));
        assert!(reach.read(HashMap::new(), NOW));
    }

    #[test]
    fn one_read_at_a_time_and_a_failed_one_makes_room_for_the_next() {
        let mut reach = Reach::default();
        assert!(reach.begin());
        assert!(!reach.begin());
        reach.failed();
        assert!(reach.begin());
        reach.read(HashMap::new(), NOW);
        assert!(reach.begin());
        reach.front();
        assert!(reach.begin(), "the one before belongs to the round before");
    }

    #[test]
    fn the_list_is_read_at_every_third_read_and_at_each_while_a_server_is_lost() {
        let ticks: Vec<u32> = (0..7).filter(|&tick| rereads_list(tick, false)).collect();
        assert_eq!(ticks, [0, 3, 6]);
        assert!(rereads_list(1, true));
    }
}
