//! Several carets as ranges in AppKit's UTF-16 units: kept sorted and apart, what a paste gives each, and where a
//! replacement the input method asks for at one caret falls at the others.

use std::ops::Range;

/// `primary` and `ranges` sorted and merged where they overlap or repeat, with the place of the range holding
/// `primary`. Ranges that only touch stay apart, as two carets on either side of a selection do.
pub fn merge(primary: Range<usize>, mut ranges: Vec<Range<usize>>) -> (Vec<Range<usize>>, usize) {
    ranges.push(primary.clone());
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<usize>> = vec![];
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start < last.end || range == *last => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    let index = merged
        .iter()
        .position(|r| r.start <= primary.start && primary.end <= r.end)
        .unwrap_or(0);
    (merged, index)
}

/// What a paste of `text` puts at each of `count` carets: one line each when the text has as many lines, without the
/// line break that ends the last, else all of it at each.
pub fn pieces(text: &str, count: usize) -> Vec<String> {
    let lines: Vec<&str> = text.strip_suffix('\n').unwrap_or(text).split('\n').collect();
    if lines.len() == count {
        lines.iter().map(|l| l.trim_end_matches('\r').to_string()).collect()
    } else {
        vec![text.to_string(); count]
    }
}

/// The ranges a replacement of `replacement` around the caret `primary` covers at each of `carets`, the same number
/// of units before and after each, within a text of `length` units; `None` when the replacement does not hold the
/// caret, as an input method's that is about other text. The input method asks so for the accent menu of a held key,
/// which replaces the letter before the caret.
pub fn spread(
    primary: &Range<usize>,
    replacement: &Range<usize>,
    carets: &[Range<usize>],
    length: usize,
) -> Option<Vec<Range<usize>>> {
    if replacement.start > primary.start || primary.end > replacement.end {
        return None;
    }
    let (before, after) = (primary.start - replacement.start, replacement.end - primary.end);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(carets.len());
    for caret in carets {
        let floor = out.last().map_or(0, |r| r.end);
        let start = caret.start.saturating_sub(before).max(floor.min(caret.start));
        out.push(start..(caret.end + after).min(length).max(caret.end));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carets_come_in_text_order_with_the_main_one_found_again() {
        assert_eq!(merge(5..5, vec![9..9, 1..1]), (vec![1..1, 5..5, 9..9], 1));
    }

    #[test]
    fn overlapping_selections_merge_and_repeated_carets_become_one() {
        let (merged, main) = merge(2..6, vec![4..8, 12..12, 12..12]);
        assert_eq!(merged, [2..8, 12..12]);
        assert_eq!(main, 0);
    }

    #[test]
    fn selections_that_only_touch_stay_apart() {
        let touching = 3..5;
        assert_eq!(merge(0..3, vec![touching]), (vec![0..3, 3..5], 0));
    }

    #[test]
    fn as_many_lines_as_carets_give_each_its_line() {
        assert_eq!(pieces("1\n2\n3\n", 3), ["1", "2", "3"]);
        assert_eq!(pieces("1\r\n2\r\n3", 3), ["1", "2", "3"]);
    }

    #[test]
    fn another_number_of_lines_goes_in_whole_at_each_caret() {
        assert_eq!(pieces("a\nb\n", 3), ["a\nb\n", "a\nb\n", "a\nb\n"]);
        assert_eq!(pieces("one", 2), ["one", "one"]);
    }

    #[test]
    fn a_replacement_of_the_letter_before_the_caret_takes_the_letter_before_each() {
        let carets = [1..1, 5..5, 9..9];
        assert_eq!(spread(&(5..5), &(4..5), &carets, 12), Some(vec![0..1, 4..5, 8..9]));
    }

    #[test]
    fn a_replacement_reaches_neither_before_the_text_nor_beyond_it_nor_into_the_caret_before() {
        let carets = [0..0, 2..2, 11..11];
        assert_eq!(spread(&(2..2), &(0..3), &carets, 12), Some(vec![0..1, 1..3, 9..12]));
    }

    #[test]
    fn a_replacement_about_other_text_is_no_replacement_at_the_carets() {
        assert_eq!(spread(&(5..5), &(0..2), &[1..1, 5..5], 9), None);
    }

    #[test]
    fn a_selection_keeps_what_it_selects_when_spread() {
        assert_eq!(spread(&(4..6), &(3..6), &[1..2, 4..6], 9), Some(vec![0..2, 3..6]));
    }
}
