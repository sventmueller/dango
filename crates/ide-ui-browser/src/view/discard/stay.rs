//! Where a tab stands between showing its page and having let its web view go, without AppKit: `P` is what the page
//! showed.

use std::time::{Duration, Instant};

/// A scroll position, from the left and from the top.
pub(super) type Scroll = (f64, f64);

pub(super) enum Stay<P> {
    /// The tab has its web view.
    Live {
        place: Place,
        /// Where to scroll once the page built again loaded.
        returning: Option<Scroll>,
    },
    /// The web view went.
    Gone { page: P, scroll: Scroll },
}

/// Where a tab with a web view is, as it last looked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    OnView,
    Away {
        since: Instant,
    },
    /// Away long enough, and the page is asked whether it may go.
    Probing {
        since: Instant,
    },
}

impl<P> Default for Stay<P> {
    fn default() -> Self {
        Stay::Live {
            place: Place::OnView,
            returning: None,
        }
    }
}

impl<P> Stay<P> {
    /// The tab looked at `now` whether it is in view; whether it is away for `after`, so that its page is to be asked.
    pub(super) fn looked(&mut self, in_view: bool, now: Instant, after: Duration) -> bool {
        let Stay::Live { place, .. } = self else {
            return false;
        };
        if in_view {
            *place = Place::OnView;
            return false;
        }
        let since = match *place {
            Place::OnView => now,
            Place::Away { since } => since,
            Place::Probing { .. } => return false,
        };
        *place = Place::Away { since };
        now.saturating_duration_since(since) >= after
    }

    /// The page of a tab that is away is asked whether it may go.
    pub(super) fn probe(&mut self) {
        if let Stay::Live { place, .. } = self
            && let Place::Away { since } = *place
        {
            *place = Place::Probing { since };
        }
    }

    /// The page answered; whether that answer still counts, as the tab was not seen in view since it was asked.
    pub(super) fn answered(&mut self) -> bool {
        if let Stay::Live { place, .. } = self
            && let Place::Probing { since } = *place
        {
            *place = Place::Away { since };
            return true;
        }
        false
    }

    /// The web view went, whose page showed `page` scrolled to `scroll`.
    pub(super) fn let_go(&mut self, page: P, scroll: Scroll) {
        *self = Stay::Gone { page, scroll };
    }

    /// The tab has a web view again; what its page showed, to load it anew.
    pub(super) fn come_back(&mut self) -> Option<P> {
        match std::mem::take(self) {
            Stay::Gone { page, scroll } => {
                *self = Stay::Live {
                    place: Place::OnView,
                    returning: Some(scroll),
                };
                Some(page)
            }
            Stay::Live { returning, .. } => {
                *self = Stay::Live {
                    place: Place::OnView,
                    returning,
                };
                None
            }
        }
    }

    /// A page finished loading; where to scroll it, once.
    pub(super) fn loaded(&mut self) -> Option<Scroll> {
        match self {
            Stay::Live { returning, .. } => returning.take(),
            Stay::Gone { .. } => None,
        }
    }

    /// What the page showed when its web view went.
    pub(super) fn page(&self) -> Option<&P> {
        match self {
            Stay::Live { .. } => None,
            Stay::Gone { page, .. } => Some(page),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFTER: Duration = Duration::from_secs(60);

    fn away(since: Instant) -> Stay<&'static str> {
        let mut stay = Stay::default();
        assert!(!stay.looked(false, since, AFTER));
        stay
    }

    #[test]
    fn a_page_is_asked_once_its_tab_was_away_long_enough() {
        let start = Instant::now();
        let mut stay = away(start);
        assert!(!stay.looked(false, start + AFTER / 2, AFTER));
        assert!(stay.looked(false, start + AFTER, AFTER));
        assert!(
            stay.looked(false, start + AFTER, AFTER),
            "a tab nobody asked is still due"
        );
        stay.probe();
        assert!(!stay.looked(false, start + AFTER * 2, AFTER), "it is being asked");
        assert!(stay.answered());
        assert!(
            stay.looked(false, start + AFTER * 2, AFTER),
            "a page that stayed is asked again"
        );
    }

    #[test]
    fn a_tab_seen_in_view_starts_its_time_anew() {
        let start = Instant::now();
        let mut stay = away(start);
        assert!(!stay.looked(true, start + AFTER, AFTER));
        assert!(!stay.looked(false, start + AFTER * 2, AFTER));
        assert!(stay.looked(false, start + AFTER * 3, AFTER));
    }

    #[test]
    fn under_memory_pressure_a_tab_out_of_view_is_due_at_once() {
        let mut stay = Stay::<()>::default();
        assert!(stay.looked(false, Instant::now(), Duration::ZERO));
    }

    #[test]
    fn an_answer_counts_for_nothing_once_the_tab_was_seen_in_view() {
        let start = Instant::now();
        let mut stay = away(start);
        stay.probe();
        assert!(!stay.looked(true, start + AFTER, AFTER));
        assert!(!stay.looked(false, start + AFTER, AFTER));
        assert!(!stay.answered());
    }

    #[test]
    fn a_tab_that_let_go_keeps_its_page_and_comes_back_to_its_scroll_position_once() {
        let start = Instant::now();
        let mut stay = away(start);
        stay.let_go("page", (0.0, 40.0));
        assert_eq!(stay.page(), Some(&"page"));
        assert!(!stay.looked(false, start + AFTER, AFTER));
        assert!(!stay.answered());
        assert_eq!(stay.loaded(), None);
        assert_eq!(stay.come_back(), Some("page"));
        assert_eq!(stay.page(), None);
        assert!(!stay.looked(false, start + AFTER, AFTER), "its time starts anew");
        assert_eq!(stay.come_back(), None);
        assert_eq!(stay.loaded(), Some((0.0, 40.0)));
        assert_eq!(stay.loaded(), None);
    }
}
