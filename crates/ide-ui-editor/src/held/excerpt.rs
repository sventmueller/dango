//! The lines an excerpt of a file stays within (E368).

use std::cell::Cell;

/// The lines, counted from 0, that the edits of an excerpt stay within: `first` up to before `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bounds {
    pub(crate) first: usize,
    pub(crate) end: usize,
}

impl Bounds {
    /// The lines `lines`, counted from 1 as a diff numbers them, at least one.
    pub(crate) fn of(lines: std::ops::Range<usize>) -> Bounds {
        let first = lines.start.saturating_sub(1);
        Bounds {
            first,
            end: (lines.end.saturating_sub(1)).max(first + 1),
        }
    }

    /// Whether an edit from line `start` to line `end`, both counted from 0, stays within.
    pub(crate) fn holds(self, start: usize, end: usize) -> bool {
        start >= self.first && end < self.end
    }

    /// Whether each of `edits`, made one after the other as the lines they replace (`start`, `old_end`) and the last
    /// line of what takes their place (`new_end`), stays within the bounds the ones before it leave.
    pub(crate) fn hold_all(self, edits: impl IntoIterator<Item = (usize, usize, usize)>) -> bool {
        let mut bounds = self;
        for (start, old_end, new_end) in edits {
            if !bounds.holds(start, old_end) {
                return false;
            }
            bounds = bounds.after(start, old_end, new_end);
        }
        true
    }

    /// The bounds after an edit that replaced the lines `start..=old_end` with `start..=new_end`: moved by an edit
    /// above, grown or shrunk by one within, the same for one below.
    pub(crate) fn after(self, start: usize, old_end: usize, new_end: usize) -> Bounds {
        let delta = |at: usize| (at + new_end).saturating_sub(old_end);
        if old_end < self.first {
            Bounds {
                first: delta(self.first),
                end: delta(self.end),
            }
        } else if start < self.end {
            Bounds {
                first: self.first,
                end: delta(self.end).max(self.first + 1),
            }
        } else {
            self
        }
    }
}

/// What an editor holds of being an excerpt: its lines.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) bounds: Cell<Option<Bounds>>,
}

#[cfg(test)]
mod tests {
    use super::Bounds;

    #[test]
    fn a_hunk_of_no_lines_still_has_one() {
        assert_eq!(Bounds::of(5..5), Bounds { first: 4, end: 5 });
        assert_eq!(Bounds::of(3..6), Bounds { first: 2, end: 5 });
        assert_eq!(Bounds::of(0..0), Bounds { first: 0, end: 1 });
    }

    #[test]
    fn edits_stay_within_the_lines() {
        let bounds = Bounds { first: 2, end: 5 };
        assert!(bounds.holds(2, 4));
        assert!(!bounds.holds(1, 2), "the line above is outside");
        assert!(!bounds.holds(4, 5), "joining the line below is outside");
    }

    #[test]
    fn the_lines_move_with_edits_above_and_grow_and_shrink_with_edits_within() {
        let bounds = Bounds { first: 10, end: 13 };
        assert_eq!(
            bounds.after(0, 0, 2),
            Bounds { first: 12, end: 15 },
            "two lines typed above"
        );
        assert_eq!(
            bounds.after(1, 3, 1),
            Bounds { first: 8, end: 11 },
            "two lines deleted above"
        );
        assert_eq!(
            bounds.after(11, 11, 13),
            Bounds { first: 10, end: 15 },
            "a paste within"
        );
        assert_eq!(
            bounds.after(10, 12, 10),
            Bounds { first: 10, end: 11 },
            "all but one joined"
        );
        assert_eq!(
            bounds.after(10, 12, 10).after(10, 10, 10),
            Bounds { first: 10, end: 11 }
        );
        assert_eq!(bounds.after(20, 20, 30), bounds, "below changes nothing");
    }

    #[test]
    fn edits_made_one_after_another_are_checked_against_the_lines_the_earlier_ones_leave() {
        let bounds = Bounds { first: 2, end: 5 };
        assert!(
            bounds.hold_all([(2, 2, 4), (6, 6, 6)]),
            "two lines typed within make room below"
        );
        assert!(!bounds.hold_all([(3, 3, 3), (5, 5, 5)]), "the line below stays outside");
        assert!(
            !bounds.hold_all([(2, 4, 2), (3, 3, 3)]),
            "a join within shrinks the lines first"
        );
        assert!(
            !bounds.hold_all([(2, 2, 2), (0, 0, 0)]),
            "a later edit above is refused too"
        );
        assert!(bounds.hold_all([]));
    }
}
