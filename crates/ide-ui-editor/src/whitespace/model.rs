//! Which units of a paragraph the whitespace overlay marks, and how, from its UTF-16 code units alone.

use std::ops::Range;

/// How the overlay marks one unit of whitespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    Space,
    Tab,
}

/// The mark of the code unit `unit`, if it is whitespace the overlay shows.
pub(super) fn mark(unit: u16) -> Option<Mark> {
    if unit == u16::from(b' ') {
        Some(Mark::Space)
    } else if unit == u16::from(b'\t') {
        Some(Mark::Tab)
    } else {
        None
    }
}

/// Where the text of a paragraph of `length` units ends before its line break, with `unit` reading its units.
pub(super) fn text_end(length: usize, unit: impl Fn(usize) -> u16) -> usize {
    (0..length)
        .rev()
        .find(|&i| unit(i) != u16::from(b'\n') && unit(i) != u16::from(b'\r'))
        .map_or(0, |i| i + 1)
}

/// Where the spaces and tabs at the end of a paragraph's text, which ends at `end`, start.
pub(super) fn trailing_start(end: usize, unit: impl Fn(usize) -> u16) -> usize {
    (0..end).rev().find(|&i| mark(unit(i)).is_none()).map_or(0, |i| i + 1)
}

/// The part of a line fragment's `span` that lies in the trailing whitespace from `trailing` on, if any does.
pub(super) fn trailing_part(span: &Range<usize>, trailing: usize) -> Option<Range<usize>> {
    let from = span.start.max(trailing);
    (from < span.end).then_some(from..span.end)
}

/// Whether a tab drawn from `left` to `right` is wide enough for its arrow.
pub(super) fn arrow_fits(left: f64, right: f64) -> bool {
    right - left > 6.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn ends(text: &str) -> (usize, usize) {
        let units = units(text);
        let end = text_end(units.len(), |i| units[i]);
        (end, trailing_start(end, |i| units[i]))
    }

    #[test]
    fn only_spaces_and_tabs_get_marks() {
        assert_eq!(mark(u16::from(b' ')), Some(Mark::Space));
        assert_eq!(mark(u16::from(b'\t')), Some(Mark::Tab));
        assert_eq!(mark(u16::from(b'x')), None);
        assert_eq!(mark(0x00A0), None, "a no-break space is text");
        assert_eq!(mark(u16::from(b'\n')), None);
    }

    #[test]
    fn the_line_break_is_not_part_of_the_text() {
        assert_eq!(ends("let x;\n"), (6, 6));
        assert_eq!(ends("let x;\r\n"), (6, 6));
        assert_eq!(ends("let x;"), (6, 6), "the last line has no break");
    }

    #[test]
    fn trailing_whitespace_starts_after_the_last_character() {
        assert_eq!(ends("a = 1; \t \n"), (9, 6));
        assert_eq!(ends("  \t\n"), (3, 0), "a blank line is trailing whitespace throughout");
        assert_eq!(ends("\n"), (0, 0));
        assert_eq!(ends(""), (0, 0));
    }

    #[test]
    fn a_wrapped_line_tints_only_its_share_of_the_trailing_whitespace() {
        assert_eq!(trailing_part(&(0..10), 6), Some(6..10));
        assert_eq!(
            trailing_part(&(10..20), 6),
            Some(10..20),
            "a fragment wholly in the trailing whitespace"
        );
        assert_eq!(trailing_part(&(0..6), 6), None, "a fragment before it");
        assert_eq!(trailing_part(&(3..3), 0), None, "an empty fragment");
    }

    #[test]
    fn a_narrow_tab_gets_no_arrow() {
        assert!(!arrow_fits(10.0, 16.0));
        assert!(arrow_fits(10.0, 16.5));
    }
}
