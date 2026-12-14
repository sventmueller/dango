//! The system's memory pressure and what the app frees under it (E315): data of tabs out of view for long that is
//! cheap to build again goes first, the longer out of view the sooner; history, scrollback, selection and unsaved text
//! are never part of it.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

/// How short the system is of memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Enough memory, or back to enough.
    Normal,
    /// The system starts compressing and swapping.
    Warning,
    /// The system is about to end processes for memory.
    Critical,
}

/// dispatch's `DISPATCH_MEMORYPRESSURE_NORMAL`, `_WARN` and `_CRITICAL`.
const NORMAL: usize = 0x1;
const WARN: usize = 0x2;
const CRITICAL: usize = 0x4;

/// Under `Warning`, how long a tab must have been out of view before its rebuildable data goes.
const WARNING_AFTER: Duration = Duration::from_secs(10 * 60);
/// Under `Critical`, the same, short enough to reach every tab the user is not switching between.
const CRITICAL_AFTER: Duration = Duration::from_secs(30);

impl Level {
    /// The level dispatch reports in a memory pressure source's data; the most severe where several are set.
    pub fn of_flags(flags: usize) -> Level {
        if flags & CRITICAL != 0 {
            Level::Critical
        } else if flags & WARN != 0 {
            Level::Warning
        } else {
            Level::Normal
        }
    }

    /// How long out of view makes a tab's rebuildable data go at this level; none where nothing goes early.
    pub fn relieve_after(self) -> Option<Duration> {
        match self {
            Level::Normal => None,
            Level::Warning => Some(WARNING_AFTER),
            Level::Critical => Some(CRITICAL_AFTER),
        }
    }
}

/// Since when each watched item is out of view, as last looked at.
#[derive(Debug)]
pub struct Unseen<K> {
    since: HashMap<K, Instant>,
}

impl<K> Default for Unseen<K> {
    fn default() -> Unseen<K> {
        Unseen { since: HashMap::new() }
    }
}

impl<K: Copy + Eq + Hash + Ord> Unseen<K> {
    /// Notes whether `key` is in view at `now`; out of view it keeps the time it first was.
    pub fn observe(&mut self, key: K, seen: bool, now: Instant) {
        if seen {
            self.since.remove(&key);
        } else {
            self.since.entry(key).or_insert(now);
        }
    }

    /// Forgets every item `alive` does not keep, such as closed tabs.
    pub fn retain(&mut self, alive: impl Fn(&K) -> bool) {
        self.since.retain(|key, _| alive(key));
    }

    /// The items out of view at least `after` at `now`, longest out of view first.
    pub fn due(&self, after: Duration, now: Instant) -> Vec<K> {
        let mut due: Vec<(Instant, K)> = (self.since.iter())
            .filter(|(_, since)| now.saturating_duration_since(**since) >= after)
            .map(|(key, since)| (*since, *key))
            .collect();
        due.sort();
        due.into_iter().map(|(_, key)| key).collect()
    }

    /// Since when `key` is out of view, if it is.
    pub fn since(&self, key: K) -> Option<Instant> {
        self.since.get(&key).copied()
    }

    /// Notes that `key` gave up what it could, so it is due again only after another full stretch out of view.
    pub fn relieved(&mut self, key: K, now: Instant) {
        if let Some(since) = self.since.get_mut(&key) {
            *since = now;
        }
    }
}

/// The system's memory pressure source while it lives, calling its handler on the main queue.
#[cfg(target_vendor = "apple")]
pub struct Watch {
    source: dispatch2::DispatchRetained<dispatch2::DispatchSource>,
}

#[cfg(target_vendor = "apple")]
impl Drop for Watch {
    fn drop(&mut self) {
        self.source.cancel();
    }
}

/// Calls `on` on the main thread with each change of the system's memory pressure, warnings and critical ones as
/// well as the return to normal, until the watch goes.
#[cfg(target_vendor = "apple")]
pub fn watch(on: impl Fn(Level) + Send + 'static) -> Watch {
    use dispatch2::{_dispatch_source_type_memorypressure, DispatchObject, DispatchQueue, DispatchSource};
    let kind = (&raw const _dispatch_source_type_memorypressure).cast_mut();
    // SAFETY: The memory pressure type takes no handle and a mask of its flags; the main queue is a valid target.
    let source = unsafe { DispatchSource::new(kind, 0, NORMAL | WARN | CRITICAL, Some(DispatchQueue::main())) };
    let reader = source.clone();
    let block = block2::RcBlock::new(move || {
        crate::lane::contained(|| on(Level::of_flags(reader.data())));
    });
    // SAFETY: dispatch copies the block, which holds only what may go to another thread, and calls it on the main
    // queue; cancelling the source in `Watch::drop` releases it and with it the source it reads.
    unsafe { source.set_event_handler_with_block(block2::RcBlock::as_ptr(&block)) };
    source.activate();
    Watch { source }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_severe_flag_decides_the_level() {
        assert_eq!(Level::of_flags(0x1), Level::Normal);
        assert_eq!(Level::of_flags(0x2), Level::Warning);
        assert_eq!(Level::of_flags(0x6), Level::Critical);
        assert_eq!(Level::of_flags(0), Level::Normal);
    }

    #[test]
    fn harder_pressure_reaches_tabs_out_of_view_for_less_time() {
        assert_eq!(Level::Normal.relieve_after(), None);
        let (warning, critical) = (Level::Warning.relieve_after(), Level::Critical.relieve_after());
        assert!(critical.is_some_and(|critical| warning.is_some_and(|warning| critical < warning)));
    }

    #[test]
    fn the_longest_out_of_view_come_first_and_a_tab_in_view_starts_anew() {
        let start = Instant::now();
        let mut unseen = Unseen::default();
        unseen.observe(1, false, start);
        unseen.observe(2, false, start + Duration::from_secs(5));
        unseen.observe(3, true, start);
        unseen.observe(1, false, start + Duration::from_secs(20));
        let now = start + Duration::from_secs(40);
        assert_eq!(unseen.due(Duration::from_secs(30), now), vec![1, 2]);
        assert_eq!(unseen.due(Duration::from_secs(36), now), vec![1]);
        unseen.observe(1, true, now);
        unseen.observe(1, false, now);
        assert_eq!(
            unseen.due(Duration::from_secs(30), now),
            vec![2],
            "back in view, its time starts anew"
        );
        unseen.retain(|key| *key != 2);
        assert!(
            unseen.due(Duration::ZERO, now).iter().all(|key| *key == 1),
            "a closed tab is forgotten"
        );
    }

    #[test]
    fn a_relieved_tab_waits_another_stretch() {
        let start = Instant::now();
        let mut unseen = Unseen::default();
        unseen.observe(7, false, start);
        let now = start + Duration::from_secs(60);
        assert_eq!(unseen.due(Duration::from_secs(30), now), vec![7]);
        unseen.relieved(7, now);
        assert!(
            unseen
                .due(Duration::from_secs(30), now + Duration::from_secs(10))
                .is_empty()
        );
        assert_eq!(unseen.since(7), Some(now));
    }
}
