//! Which hidden terminals keep their Metal surface: those in the tabs of a tab group that went out of view last stay
//! warm for a while, so switching back to one draws at once from the shared atlas; any other parks soon.

use std::time::{Duration, Instant};

/// A hidden terminal not among the warm ones parks this long after it went out of view.
pub(crate) const PARK_AFTER: Duration = Duration::from_secs(2);
/// One among them parks this long after.
pub(crate) const KEEP_WARM: Duration = Duration::from_secs(30);
/// How many tabs of a tab group that went out of view last stay warm.
pub(crate) const WARM_TABS: usize = 3;

/// Where a hidden terminal is: its window's tab group, or the window where it has none, and its window, by address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) group: usize,
    pub(crate) window: usize,
}

#[derive(Debug)]
struct Entry {
    view: u64,
    place: Option<Place>,
    since: Instant,
}

/// The terminals out of view that still have a surface, the one hidden last first.
#[derive(Debug, Default)]
pub(crate) struct Hidden {
    entries: Vec<Entry>,
}

impl Hidden {
    /// Terminal `view` went out of view at `since`, in `place`, or in no window; the terminals of its group that are
    /// no longer warm now.
    pub(crate) fn hide(&mut self, view: u64, place: Option<Place>, since: Instant) -> Vec<u64> {
        self.forget(view);
        let warm_before: Vec<u64> = place.map_or_else(Vec::new, |place| self.warm_in(place.group));
        self.entries.insert(0, Entry { view, place, since });
        let warm_after = place.map_or_else(Vec::new, |place| self.warm_in(place.group));
        warm_before
            .into_iter()
            .filter(|view| !warm_after.contains(view))
            .collect()
    }

    /// Terminal `view` shows again, parked or went.
    pub(crate) fn forget(&mut self, view: u64) {
        self.entries.retain(|entry| entry.view != view);
    }

    /// When terminal `view` parks; none where it is not out of view.
    pub(crate) fn park_at(&self, view: u64) -> Option<Instant> {
        let entry = self.entries.iter().find(|entry| entry.view == view)?;
        let warm = entry
            .place
            .is_some_and(|place| self.warm_in(place.group).contains(&view));
        Some(entry.since + if warm { KEEP_WARM } else { PARK_AFTER })
    }

    /// The hidden terminals of `group` in the `WARM_TABS` windows hidden last.
    fn warm_in(&self, group: usize) -> Vec<u64> {
        let mut windows: Vec<usize> = Vec::new();
        let mut warm = Vec::new();
        for entry in &self.entries {
            let Some(place) = entry.place.filter(|place| place.group == group) else {
                continue;
            };
            if !windows.contains(&place.window) {
                if windows.len() == WARM_TABS {
                    break;
                }
                windows.push(place.window);
            }
            warm.push(entry.view);
        }
        warm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(window: usize) -> Option<Place> {
        Some(Place { group: 1, window })
    }

    #[test]
    fn the_tabs_hidden_last_stay_warm_and_an_older_one_parks_soon() {
        let start = Instant::now();
        let mut hidden = Hidden::default();
        assert!(hidden.hide(10, tab(10), start).is_empty());
        assert_eq!(hidden.park_at(10), Some(start + KEEP_WARM), "the tab in front before");
        for (view, window) in [(20, 20), (21, 20), (30, 30)] {
            assert!(hidden.hide(view, tab(window), start).is_empty());
        }
        assert_eq!(hidden.park_at(21), Some(start + KEEP_WARM), "both panes of one tab");
        let later = start + Duration::from_secs(1);
        assert_eq!(hidden.hide(40, tab(40), later), [10], "the fourth tab cools the first");
        assert_eq!(hidden.park_at(10), Some(start + PARK_AFTER));
        assert_eq!(hidden.park_at(40), Some(later + KEEP_WARM));
        hidden.forget(40);
        assert_eq!(
            hidden.park_at(10),
            Some(start + KEEP_WARM),
            "warm again once that one shows"
        );
        assert_eq!(hidden.park_at(40), None);
    }

    #[test]
    fn tab_groups_keep_their_warm_tabs_apart_and_a_terminal_in_no_window_parks_soon() {
        let start = Instant::now();
        let mut hidden = Hidden::default();
        for window in 1..=WARM_TABS {
            hidden.hide(u64::try_from(window).unwrap(), tab(window), start);
        }
        let other = Some(Place { group: 2, window: 99 });
        assert!(
            hidden.hide(99, other, start).is_empty(),
            "another group's tab cools none"
        );
        assert_eq!(hidden.park_at(1), Some(start + KEEP_WARM));
        assert_eq!(hidden.park_at(99), Some(start + KEEP_WARM));
        hidden.hide(7, None, start);
        assert_eq!(hidden.park_at(7), Some(start + PARK_AFTER));
    }
}
