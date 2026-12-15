//! The decisions of typing help that need no view: what the input system meant and which line to go to.

use std::ops::Range;

/// Whether the input system's `typed` text in place of `replaced`, with the caret at `caret`, is macOS's period
/// after a double space; `before` reads the replaced text, only once the rest fits.
pub(super) fn is_double_space(
    replaced: Range<usize>,
    caret: Range<usize>,
    typed: Option<&str>,
    before: impl FnOnce() -> String,
) -> bool {
    replaced.len() == 1 && caret.is_empty() && replaced.end == caret.start && typed == Some(". ") && before() == " "
}

/// The one character of `text`, if it holds exactly one.
pub(super) fn single(text: &str) -> Option<char> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// The line, from 0, that the user's `input` names in a text of `count` lines, kept within the text.
pub(super) fn line_to_go(input: &str, count: usize) -> Option<usize> {
    let line = input.trim().parse::<usize>().ok()?;
    Some(line.clamp(1, count.max(1)) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_period_for_the_space_before_the_caret_is_the_double_space_substitution() {
        assert!(is_double_space(4..5, 5..5, Some(". "), || " ".into()));
    }

    #[test]
    fn other_replacements_are_typing_as_usual() {
        assert!(!is_double_space(4..5, 5..7, Some(". "), || " ".into()), "a selection");
        assert!(!is_double_space(3..5, 5..5, Some(". "), || " ".into()), "two units");
        assert!(
            !is_double_space(2..3, 5..5, Some(". "), || " ".into()),
            "away from the caret"
        );
        assert!(!is_double_space(4..5, 5..5, Some("."), || " ".into()));
        assert!(
            !is_double_space(4..5, 5..5, Some(". "), || "x".into()),
            "not a space it replaces"
        );
        assert!(!is_double_space(4..5, 5..5, None, || " ".into()));
    }

    #[test]
    fn the_replaced_text_is_read_only_when_the_rest_fits() {
        let mut read = false;
        assert!(!is_double_space(0..2, 2..2, Some(". "), || {
            read = true;
            " ".into()
        }));
        assert!(!read);
    }

    #[test]
    fn only_a_single_character_closes_brackets() {
        assert_eq!(single("("), Some('('));
        assert_eq!(single("é"), Some('é'));
        assert_eq!(single("()"), None);
        assert_eq!(single(""), None);
    }

    #[test]
    fn a_line_number_counts_from_one_and_stays_in_the_text() {
        assert_eq!(line_to_go(" 12 ", 100), Some(11));
        assert_eq!(line_to_go("1", 100), Some(0));
        assert_eq!(line_to_go("0", 100), Some(0), "before the first line");
        assert_eq!(line_to_go("500", 100), Some(99), "past the last line");
        assert_eq!(line_to_go("3", 0), Some(0), "an empty text has its one line");
    }

    #[test]
    fn what_is_not_a_line_number_goes_nowhere() {
        assert_eq!(line_to_go("", 10), None);
        assert_eq!(line_to_go("-3", 10), None);
        assert_eq!(line_to_go("ten", 10), None);
    }
}
