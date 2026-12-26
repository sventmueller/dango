//! The bookkeeping of several carets that needs no view: which commands run at each, how carets done move while the
//! others are edited, and the geometry of adding one.

use std::ops::Range;

/// Whether the keyboard command `name` runs at every caret; any other leaves one caret.
pub(super) fn runs_everywhere(name: &str) -> bool {
    [
        "move",
        "delete",
        "insert",
        "transpose",
        "capitalize",
        "lowercase",
        "uppercase",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

/// Whether the keyboard command `name` types, which keeps gathering into the typing's undo step.
pub(super) fn types(name: &str) -> bool {
    name.starts_with("insert")
}

/// Whether the keyboard command `name` deletes text behind the caret.
pub(super) fn deletes_forward(name: &str) -> bool {
    ["deleteForward", "deleteWordForward", "deleteToEndOf"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// The order an operation goes through the carets, against the direction it deletes in, so that text it takes joins no
/// other caret's; and what the deletions so far left of the selections still waiting, which keep the places they had
/// before the first.
#[derive(Debug)]
pub(super) struct Sweep {
    forward: bool,
    /// How far the deletions so far reach towards the selections still waiting, in the text before the first.
    reach: Option<usize>,
    /// How many code units went before the selections still waiting.
    taken: usize,
}

impl Sweep {
    /// From the last caret to the first.
    pub(super) fn backward() -> Self {
        Self {
            forward: false,
            reach: None,
            taken: 0,
        }
    }

    /// From the first caret to the last.
    pub(super) fn forward() -> Self {
        Self {
            forward: true,
            ..Self::backward()
        }
    }

    pub(super) fn is_forward(&self) -> bool {
        self.forward
    }

    /// The places of `count` carets in the order their turn comes.
    pub(super) fn order(&self, count: usize) -> Vec<usize> {
        if self.forward {
            (0..count).collect()
        } else {
            (0..count).rev().collect()
        }
    }

    /// Where `waiting` is now, without what the deletions took of it; `None` when they took the text it stood in.
    pub(super) fn left_of(&self, waiting: &Range<usize>) -> Option<Range<usize>> {
        let Some(reach) = self.reach else {
            return Some(waiting.clone());
        };
        if self.forward {
            let left = right_of(waiting, reach)?;
            Some(left.start - self.taken..left.end - self.taken)
        } else {
            left_of(waiting, reach)
        }
    }

    /// Where the text the deletions took was, on the side of the selections still waiting.
    pub(super) fn edge(&self) -> usize {
        self.reach.unwrap_or(0) - self.taken
    }

    /// Notes that the operation left its caret at `start` and the text `grown` code units longer.
    pub(super) fn record(&mut self, start: usize, grown: isize) {
        if grown >= 0 {
            return;
        }
        if self.forward {
            let shrunk = grown.unsigned_abs();
            let end = start + shrunk + self.taken;
            self.reach = Some(self.reach.map_or(end, |reach| reach.max(end)));
            self.taken += shrunk;
        } else {
            self.reach = Some(self.reach.map_or(start, |reach| reach.min(start)));
        }
    }
}

/// What an operation that shrank the text back to `start` left of `waiting`, a selection before the operation's own;
/// `None` when it took it all.
fn left_of(waiting: &Range<usize>, start: usize) -> Option<Range<usize>> {
    if waiting.end <= start {
        return Some(waiting.clone());
    }
    (waiting.start < start).then_some(waiting.start..start)
}

/// What an operation that took the text up to `end` left of `waiting`, a selection behind the operation's own; `None`
/// when it took it all.
fn right_of(waiting: &Range<usize>, end: usize) -> Option<Range<usize>> {
    if waiting.start >= end {
        return Some(waiting.clone());
    }
    (waiting.end > end).then_some(end..waiting.end)
}

/// Moves the carets `done` by `grown` code units, after an edit at a caret before all of them.
pub(super) fn shift(done: &mut [(usize, Range<usize>)], grown: isize) {
    for (_, range) in done {
        *range = range.start.saturating_add_signed(grown)..range.end.saturating_add_signed(grown);
    }
}

/// The caret at place `primary` and the others in document order, from carets numbered by their place.
pub(super) fn split(mut done: Vec<(usize, Range<usize>)>, primary: usize) -> (Option<Range<usize>>, Vec<Range<usize>>) {
    done.sort_by_key(|(index, _)| *index);
    let main = done.iter().find(|(i, _)| *i == primary).map(|(_, r)| r.clone());
    let others = done
        .into_iter()
        .filter(|(i, _)| *i != primary)
        .map(|(_, r)| r)
        .collect();
    (main, others)
}

/// The lines a column block from line `first` to line `last` covers, in the order of the drag, so the line the drag
/// ends on comes last.
pub(super) fn column_lines(first: usize, last: usize) -> Vec<usize> {
    if first <= last {
        (first..=last).collect()
    } else {
        (last..=first).rev().collect()
    }
}

/// How many UTF-16 code units of line break end a line, from the two units before the next line's start.
pub(super) fn newline_length(second_last: Option<u16>, last: Option<u16>) -> usize {
    match (second_last, last) {
        (Some(0x0D), Some(0x0A)) => 2,
        (_, Some(0x0A | 0x0D)) => 1,
        _ => 0,
    }
}

/// Whether the mouse moved by `dx` and `dy` points since it went down far enough to drag a column.
pub(super) fn is_drag(dx: f64, dy: f64) -> bool {
    dx.abs() > 3.0 || dy.abs() > 3.0
}

/// Whether a caret that moved from height `before` to `after` reached another row in the direction it was sent.
pub(super) fn on_other_row(before: f64, after: f64, up: bool) -> bool {
    if up { after < before } else { after > before }
}

/// The first place `find` names in a text of `length` units behind `own`, else from the text's start on, that overlaps
/// none of `taken`. `find` gives the first place within a range.
pub(super) fn next_occurrence(
    own: &Range<usize>,
    taken: &[Range<usize>],
    length: usize,
    find: impl Fn(Range<usize>) -> Option<Range<usize>>,
) -> Option<Range<usize>> {
    [own.end, 0].into_iter().find_map(|mut from| {
        while let Some(found) = find(from..length).filter(|found| !found.is_empty()) {
            let overlap = taken
                .iter()
                .filter(|other| other.start < found.end && found.start < other.end);
            match overlap.map(|other| other.end).max() {
                Some(end) => from = end,
                None => return Some(found),
            }
        }
        None
    })
}

/// `own` and every place adding the next occurrence finds one after the other in a text of `length` units; `None` once
/// there are `limit` of them.
pub(super) fn occurrences(
    own: &Range<usize>,
    length: usize,
    limit: usize,
    find: impl Fn(Range<usize>) -> Option<Range<usize>>,
) -> Option<Vec<Range<usize>>> {
    let mut places = vec![own.clone()];
    let mut last = own.clone();
    while let Some(found) = next_occurrence(&last, &places, length, &find) {
        if places.len() + 1 >= limit {
            return None;
        }
        places.push(found.clone());
        last = found;
    }
    Some(places)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_deletions_insertions_and_case_changes_run_at_every_caret() {
        for name in [
            "moveLeft:",
            "deleteBackward:",
            "insertNewline:",
            "transpose:",
            "capitalizeWord:",
            "lowercaseWord:",
            "uppercaseWord:",
        ] {
            assert!(runs_everywhere(name), "{name}");
        }
        for name in ["cancelOperation:", "selectAll:", "scrollPageDown:", "complete:"] {
            assert!(!runs_everywhere(name), "{name}");
        }
    }

    #[test]
    fn only_insertions_count_as_typing() {
        assert!(types("insertText:"));
        assert!(types("insertTab:"));
        assert!(!types("deleteBackward:"));
        assert!(!types("moveRight:"));
    }

    #[test]
    fn carets_done_move_with_the_text_and_stop_at_its_start() {
        let mut done = vec![(2, 10..12), (1, 5..5)];
        shift(&mut done, 3);
        assert_eq!(done, vec![(2, 13..15), (1, 8..8)]);
        shift(&mut done, -10);
        assert_eq!(
            done,
            vec![(2, 3..5), (1, 0..0)],
            "a shrinking text never moves a caret before its start"
        );
    }

    #[test]
    fn a_caret_in_text_a_later_one_deleted_is_not_run_again() {
        assert_eq!(
            left_of(&(3..3), 0),
            None,
            "⌘⌫ at 8 took the text the caret at 3 stood in"
        );
        assert_eq!(
            left_of(&(3..3), 3),
            Some(3..3),
            "a deletion that ends at the caret leaves it"
        );
        assert_eq!(left_of(&(1..6), 4), Some(1..4), "a selection keeps what is left of it");
        assert_eq!(left_of(&(4..6), 4), None, "a selection whose text is gone");
        assert_eq!(left_of(&(1..2), 4), Some(1..2));
    }

    #[test]
    fn a_selection_behind_a_forward_deletion_keeps_what_is_left_of_it() {
        assert_eq!(right_of(&(5..5), 8), None);
        assert_eq!(right_of(&(8..8), 8), Some(8..8), "a caret right behind the deletion");
        assert_eq!(right_of(&(5..11), 8), Some(8..11));
        assert_eq!(right_of(&(5..8), 8), None);
        assert_eq!(right_of(&(9..12), 8), Some(9..12));
    }

    /// `text` after an operation at every caret of `at` that deletes what `reach` names, and where the carets are.
    fn swept(
        mut sweep: Sweep,
        text: &str,
        at: &[usize],
        reach: impl Fn(&str, usize) -> Range<usize>,
    ) -> (String, Vec<usize>) {
        let mut text = text.to_string();
        let mut done = vec![];
        for index in sweep.order(at.len()) {
            let Some(caret) = sweep.left_of(&(at[index]..at[index])) else {
                done.push((index, sweep.edge()..sweep.edge()));
                continue;
            };
            let taken = reach(&text, caret.start);
            let grown = -isize::try_from(taken.len()).unwrap();
            text.replace_range(taken.clone(), "");
            sweep.record(taken.start, grown);
            if !sweep.is_forward() {
                shift(&mut done, grown);
            }
            done.push((index, taken.start..taken.start));
        }
        done.sort_by_key(|(index, _)| *index);
        (text, done.into_iter().map(|(_, range)| range.start).collect())
    }

    #[test]
    fn deleting_at_several_carets_of_a_line_takes_only_what_each_would() {
        let line_start = |text: &str, at: usize| text[..at].rfind('\n').map_or(0, |found| found + 1)..at;
        let (text, carets) = swept(Sweep::backward(), "abcdefghXYZ", &[3, 8], line_start);
        assert_eq!((text.as_str(), carets), ("XYZ", vec![0, 0]));
        let (text, carets) = swept(Sweep::backward(), "ab\ncdef", &[1, 4, 6], line_start);
        assert_eq!((text.as_str(), carets), ("b\nf", vec![0, 2, 2]));

        let word_start = |text: &str, at: usize| text[..at].trim_end().rfind(' ').map_or(0, |found| found + 1)..at;
        let (text, _) = swept(Sweep::backward(), "one two three", &[5, 7, 10], word_start);
        assert_eq!(text, "one  ree", "two carets in one word");

        let line_end = |text: &str, at: usize| match text[at..].find('\n') {
            Some(0) => at..at + 1,
            Some(found) => at..at + found,
            None => at..text.len(),
        };
        let (text, carets) = swept(Sweep::forward(), "abcdefgh\nnext", &[3, 5, 8], line_end);
        assert_eq!(
            (text.as_str(), carets),
            ("abcnext", vec![3, 3, 3]),
            "the caret at the line's end joins the next line, which the others leave alone"
        );
    }

    #[test]
    fn only_forward_deletions_go_from_the_first_caret_on() {
        for name in [
            "deleteForward:",
            "deleteWordForward:",
            "deleteToEndOfLine:",
            "deleteToEndOfParagraph:",
        ] {
            assert!(deletes_forward(name), "{name}");
        }
        for name in [
            "deleteBackward:",
            "deleteWordBackward:",
            "deleteToBeginningOfLine:",
            "moveForward:",
        ] {
            assert!(!deletes_forward(name), "{name}");
        }
    }

    #[test]
    fn the_primary_caret_is_taken_out_and_the_others_keep_document_order() {
        let done = vec![(2, 20..20), (0, 1..1), (1, 9..12)];
        assert_eq!(split(done, 1), (Some(9..12), vec![1..1, 20..20]));
        let (main, others) = split(vec![(0, 4..4)], 3);
        assert_eq!(main, None, "a primary that is gone");
        assert_eq!(others.first(), Some(&(4..4)));
        assert_eq!(others.len(), 1);
    }

    #[test]
    fn a_column_lists_its_lines_in_the_direction_of_the_drag() {
        assert_eq!(column_lines(2, 4), vec![2, 3, 4]);
        assert_eq!(column_lines(4, 2), vec![4, 3, 2]);
        assert_eq!(column_lines(7, 7), vec![7]);
    }

    #[test]
    fn a_line_break_is_as_long_as_its_units() {
        assert_eq!(newline_length(Some(0x0D), Some(0x0A)), 2, "CRLF");
        assert_eq!(newline_length(Some(b'a'.into()), Some(0x0A)), 1, "LF");
        assert_eq!(newline_length(Some(b'a'.into()), Some(0x0D)), 1, "CR");
        assert_eq!(newline_length(None, Some(0x0A)), 1, "LF at the text's start");
        assert_eq!(newline_length(Some(b'a'.into()), Some(b'b'.into())), 0);
        assert_eq!(newline_length(None, None), 0);
    }

    #[test]
    fn a_column_drag_starts_beyond_three_points_either_way() {
        assert!(!is_drag(3.0, -3.0));
        assert!(is_drag(3.5, 0.0));
        assert!(is_drag(0.0, -4.0));
    }

    #[test]
    fn a_caret_reached_another_row_only_when_it_moved_the_way_it_was_sent() {
        assert!(on_other_row(40.0, 20.0, true));
        assert!(!on_other_row(40.0, 40.0, true), "the first row stays");
        assert!(on_other_row(40.0, 60.0, false));
        assert!(!on_other_row(40.0, 40.0, false), "the last row stays");
        assert!(!on_other_row(40.0, 60.0, true));
    }

    /// Where `needle` is first within a range of `text`, both in ASCII.
    fn finder<'a>(text: &'a str, needle: &'a str) -> impl Fn(Range<usize>) -> Option<Range<usize>> + 'a {
        move |range| {
            let start = range.start + text[range].find(needle)?;
            Some(start..start + needle.len())
        }
    }

    #[test]
    fn every_occurrence_is_found_once_from_the_selection_round_the_text() {
        let text = "ab ab AB ab";
        let found = occurrences(&(3..5), text.len(), 1000, finder(text, "ab"));
        assert_eq!(found, Some(vec![3..5, 9..11, 0..2]));
        assert_eq!(
            occurrences(&(0..1), 1, 1000, finder("x", "x")).map(|all| all.len()),
            Some(1)
        );
        let overlapping = occurrences(&(1..3), 5, 1000, finder("aaaaa", "aa"));
        assert_eq!(overlapping, Some(vec![1..3, 3..5]), "no place overlaps the selection");
    }

    #[test]
    fn the_next_occurrence_goes_round_past_what_is_selected() {
        let alone = |own: Range<usize>, text: &str| {
            next_occurrence(&own, std::slice::from_ref(&own), text.len(), finder(text, "aa"))
        };
        assert_eq!(alone(1..3, "aaa"), None, "it would overlap the selection");
        assert_eq!(alone(3..5, "aaaaa"), Some(0..2));
        assert_eq!(alone(3..5, "aaaaaaa"), Some(5..7));
        let next = |own: Range<usize>, taken: &[Range<usize>], text: &str, needle| {
            next_occurrence(&own, taken, text.len(), finder(text, needle))
        };
        let selected = [0..2, 6..8];
        assert_eq!(
            next(6..8, &selected, "ab ab ab", "ab"),
            Some(3..5),
            "past the first one"
        );
        assert_eq!(next(3..5, &[0..2, 3..5, 6..8], "ab ab ab", "ab"), None);
    }

    #[test]
    fn from_the_limit_on_none_is_selected() {
        let text = "x".repeat(1000);
        assert_eq!(occurrences(&(0..1), 1000, 1000, finder(&text, "x")), None);
        assert_eq!(
            occurrences(&(0..1), 999, 1000, finder(&text[..999], "x")).map(|all| all.len()),
            Some(999)
        );
    }
}
