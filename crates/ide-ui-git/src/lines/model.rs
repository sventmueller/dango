//! How the old and the new state of a diff share its rows, without AppKit (E568): which lines stand side by side, which
//! layout a width has room for, and how many lines a text wraps into.

use ide_git::{Line, LineKind};

/// The width in points below which every diff shows in one column.
pub(crate) const NARROWEST: f64 = 700.0;

/// How a diff shows its two states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Columns {
    /// Removed lines above the added ones that take their place.
    #[default]
    One,
    /// The old state on the left, the new one on the right.
    Two,
}

impl Columns {
    /// What shows of this choice in a view `width` points wide.
    pub(crate) fn fitting(self, width: f64) -> Columns {
        if width < NARROWEST { Columns::One } else { self }
    }
}

/// One of the two states of a diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Old,
    New,
}

/// The room a line's text takes where it wraps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Room {
    /// Its width in the narrow characters of a fixed-width font.
    width: usize,
    /// Whether it has characters of another font, which may make its lines taller.
    foreign: bool,
}

impl Room {
    /// Adds `times` times the character `c`: a wide East Asian one counts as two narrow ones, any other the font may
    /// lack as three.
    pub(crate) fn add(&mut self, c: char, times: usize) {
        let width = match c {
            '\0'..='\u{2ff}' | '\u{370}'..='\u{4ff}' | '\u{2010}'..='\u{2027}' | '\u{2500}'..='\u{257f}' => 1,
            '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}' => 2,
            _ => 3,
        };
        self.width += width * times;
        self.foreign |= width > 1;
    }

    /// The room of this text and of `other` beside it, whose lines count alike.
    pub(crate) fn beside(self, other: Room) -> Room {
        Room {
            width: self.width.max(other.width),
            foreign: self.foreign || other.foreign,
        }
    }

    /// How many lines the text wraps into at most where `per_line` narrow characters fit.
    pub(crate) fn lines(self, per_line: usize) -> usize {
        // A wide character that no longer fits leaves its room at the end of a line empty.
        let lost = if self.foreign { 2 } else { 0 };
        self.width.max(1).div_ceil(per_line.saturating_sub(lost).max(1))
    }

    pub(crate) fn is_foreign(self) -> bool {
        self.foreign
    }
}

/// The lines of a hunk that share a row in two columns, by their place in the hunk; an unchanged line stands on both
/// sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pair {
    old: Option<usize>,
    new: Option<usize>,
    room: Room,
}

impl Pair {
    /// The line on `side`; `None` where the other side's line has no counterpart.
    pub(crate) fn line(self, side: Side) -> Option<usize> {
        match side {
            Side::Old => self.old,
            Side::New => self.new,
        }
    }

    /// The lines of the row, an unchanged one once.
    pub(crate) fn lines(self) -> impl Iterator<Item = usize> {
        self.old
            .into_iter()
            .chain(self.new.filter(|new| Some(*new) != self.old))
    }

    /// The room its texts take, side by side.
    pub(crate) fn room(self) -> Room {
        self.room
    }
}

/// The rows of `lines`, the lines of a hunk or its first ones, each text of which takes the `room` told. In each run
/// of changes the removed and added lines pair up in order, as the marks inside them do; a line of a moved block, for
/// which `moved` holds, stands alone, as its counterpart is elsewhere.
pub(crate) fn pairs(lines: &[Line], moved: impl Fn(usize) -> bool, room: impl Fn(&Line) -> Room) -> Vec<Pair> {
    let of = |at: Option<usize>| at.and_then(|at| lines.get(at)).map(&room).unwrap_or_default();
    let row = |old: Option<usize>, new: Option<usize>| Pair {
        old,
        new,
        room: if old == new { of(old) } else { of(old).beside(of(new)) },
    };
    let mut rows = Vec::with_capacity(lines.len());
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    for (at, line) in lines.iter().enumerate() {
        match line.kind {
            LineKind::Added => added.push(at),
            LineKind::Removed => {
                if !added.is_empty() {
                    join(&mut rows, &mut removed, &mut added, &moved, &row);
                }
                removed.push(at);
            }
            LineKind::Context => {
                join(&mut rows, &mut removed, &mut added, &moved, &row);
                rows.push(row(Some(at), Some(at)));
            }
        }
    }
    join(&mut rows, &mut removed, &mut added, &moved, &row);
    rows
}

/// Ends a run of changes: its `removed` and `added` lines become rows.
fn join(
    rows: &mut Vec<Pair>,
    removed: &mut Vec<usize>,
    added: &mut Vec<usize>,
    moved: &impl Fn(usize) -> bool,
    row: &impl Fn(Option<usize>, Option<usize>) -> Pair,
) {
    let mut added = added.drain(..).peekable();
    for old in removed.drain(..) {
        if moved(old) {
            rows.push(row(Some(old), None));
            continue;
        }
        while let Some(alone) = added.next_if(|new| moved(*new)) {
            rows.push(row(None, Some(alone)));
        }
        rows.push(row(Some(old), added.next()));
    }
    rows.extend(added.map(|new| row(None, Some(new))));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line for each sign of `kinds`: a blank for an unchanged one, `-` and `+`.
    fn lines(kinds: &str) -> Vec<Line> {
        kinds
            .chars()
            .map(|sign| Line {
                kind: match sign {
                    '-' => LineKind::Removed,
                    '+' => LineKind::Added,
                    _ => LineKind::Context,
                },
                old_number: None,
                new_number: None,
                content: Vec::new(),
                missing_newline: false,
            })
            .collect()
    }

    fn room(text: &str) -> Room {
        let mut room = Room::default();
        for c in text.chars() {
            room.add(c, 1);
        }
        room
    }

    fn paired(kinds: &str, moved: &[usize]) -> Vec<(Option<usize>, Option<usize>)> {
        pairs(&lines(kinds), |at| moved.contains(&at), |_| Room::default())
            .into_iter()
            .map(|pair| (pair.line(Side::Old), pair.line(Side::New)))
            .collect()
    }

    #[test]
    fn unchanged_lines_stand_on_both_sides_and_changed_ones_beside_each_other() {
        assert_eq!(
            paired(" -+ ", &[]),
            [(Some(0), Some(0)), (Some(1), Some(2)), (Some(3), Some(3))]
        );
        assert!(paired("", &[]).is_empty());
    }

    #[test]
    fn the_longer_side_of_an_uneven_change_goes_on_alone() {
        assert_eq!(
            paired("---+", &[]),
            [(Some(0), Some(3)), (Some(1), None), (Some(2), None)]
        );
        assert_eq!(
            paired("-+++", &[]),
            [(Some(0), Some(1)), (None, Some(2)), (None, Some(3))]
        );
    }

    #[test]
    fn a_change_of_one_side_leaves_the_other_empty() {
        assert_eq!(paired("++", &[]), [(None, Some(0)), (None, Some(1))]);
        assert_eq!(paired("--", &[]), [(Some(0), None), (Some(1), None)]);
    }

    #[test]
    fn a_new_run_of_changes_pairs_anew() {
        assert_eq!(
            paired("--+-+", &[]),
            [(Some(0), Some(2)), (Some(1), None), (Some(3), Some(4))]
        );
        assert_eq!(
            paired("- +", &[]),
            [(Some(0), None), (Some(1), Some(1)), (None, Some(2))]
        );
    }

    #[test]
    fn moved_lines_stand_alone_and_the_others_still_pair() {
        assert_eq!(
            paired("---+", &[0, 1]),
            [(Some(0), None), (Some(1), None), (Some(2), Some(3))]
        );
        assert_eq!(
            paired("-+++", &[1, 2]),
            [(None, Some(1)), (None, Some(2)), (Some(0), Some(3))]
        );
        assert_eq!(paired("-+", &[0, 1]), [(Some(0), None), (None, Some(1))]);
    }

    #[test]
    fn a_row_names_each_of_its_lines_once() {
        let room = Room::default();
        let of = |old, new| Pair { old, new, room }.lines().collect::<Vec<_>>();
        assert_eq!(of(Some(4), Some(4)), [4]);
        assert_eq!(of(Some(4), Some(6)), [4, 6]);
        assert_eq!(of(None, Some(6)), [6]);
        assert_eq!(of(Some(4), None), [4]);
    }

    #[test]
    fn a_narrow_view_shows_one_column_whatever_was_chosen() {
        assert_eq!(Columns::Two.fitting(NARROWEST - 1.0), Columns::One);
        assert_eq!(Columns::Two.fitting(NARROWEST), Columns::Two);
        assert_eq!(Columns::One.fitting(2000.0), Columns::One);
    }

    #[test]
    fn a_text_wraps_by_the_room_its_characters_take() {
        assert_eq!(room("let grüße = 1;").width, 14);
        assert_eq!(room("変更").width, 4);
        assert_eq!(room("🙂").width, 3);
        assert!(!room("grüße").is_foreign() && room("変更").is_foreign());
        let forty = room(&"x".repeat(40));
        assert_eq!((forty.lines(40), forty.lines(39), forty.lines(0)), (1, 2, 40));
        assert_eq!(Room::default().lines(40), 1, "an empty line is a line");
        assert_eq!(room(&"変".repeat(20)).lines(11), 5, "each line holds five of them");
        let row = forty.beside(room("変"));
        assert_eq!((row.width, row.is_foreign()), (40, true));
    }
}
