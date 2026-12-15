//! The arithmetic of lines and UTF-16 ranges the painting needs, apart from the view.

use std::ops::Range;

use ide_document::{Text, Unit};

/// Lines beyond the screen coloured with it, so a short scroll shows colour at once.
const MARGIN: usize = 40;

/// The lines from line `top` to line `bottom` of a text of `count` lines, with a margin on both sides; without a line
/// at the bottom, as below the text's end, the screen counts as 80 lines.
pub(super) fn with_margin(top: Option<usize>, bottom: Option<usize>, count: usize) -> Range<usize> {
    let top = top.unwrap_or(0);
    let bottom = bottom.unwrap_or(top + 80);
    top.saturating_sub(MARGIN)..(bottom + MARGIN).min(count)
}

/// The lines of `visible` from `top`, the line at the top of the screen, down.
pub(super) fn from_top(top: Option<usize>, visible: &Range<usize>) -> Range<usize> {
    let top = top.unwrap_or(visible.start);
    top.clamp(visible.start, visible.end)..visible.end
}

/// The lines of `text` the UTF-16 range `range` touches; offsets beyond the text count as its end.
pub(super) fn touched(text: &Text, range: &Range<usize>) -> Range<usize> {
    let line = |utf16: usize| {
        text.utf16_to_byte(utf16.min(text.len_utf16()))
            .map_or(0, |byte| text.line_of(byte))
    };
    line(range.start)..line(range.end) + 1
}

/// The UTF-16 range of line `line` of `text`, `length` units long, with its line break.
pub(super) fn line_range(text: &Text, line: usize, length: usize) -> Option<Range<usize>> {
    let utf16 = |byte: usize| text.byte_to_utf16(byte).ok();
    let start = text.offset(line, 0, Unit::Utf16).ok().and_then(utf16)?;
    let end = text
        .offset(line + 1, 0, Unit::Utf16)
        .ok()
        .and_then(utf16)
        .unwrap_or(length);
    Some(start..end)
}

/// Columns `start..end` of a line that takes `line` of the text, where any of them are inside it.
pub(super) fn part(line: Range<usize>, start: u32, end: u32) -> Option<Range<usize>> {
    let from = line.start + start as usize;
    let to = (line.start + end as usize).min(line.end);
    (from < to).then_some(from..to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_painted_lines_reach_a_margin_beyond_the_screen_within_the_text() {
        assert_eq!(with_margin(Some(100), Some(140), 1000), 60..180);
        assert_eq!(with_margin(Some(10), Some(50), 70), 0..70);
        assert_eq!(
            with_margin(None, None, 1000),
            0..120,
            "an unknown screen is 80 lines from the top"
        );
        assert_eq!(with_margin(Some(500), None, 1000), 460..620);
    }

    #[test]
    fn the_lines_from_the_top_of_the_screen_stay_within_the_visible_ones() {
        assert_eq!(from_top(Some(70), &(30..150)), 70..150);
        assert_eq!(from_top(Some(10), &(30..150)), 30..150);
        assert_eq!(from_top(Some(200), &(30..150)), 150..150);
        assert_eq!(from_top(None, &(30..150)), 30..150);
    }

    #[test]
    fn a_range_touches_the_lines_from_its_start_to_its_end() {
        let text = Text::new("ab\ncd\nef");
        assert_eq!(touched(&text, &(0..1)), 0..1);
        assert_eq!(touched(&text, &(1..4)), 0..2);
        assert_eq!(touched(&text, &(7..99)), 2..3, "past the end counts as the last line");
    }

    #[test]
    fn a_lines_range_holds_its_line_break_and_the_last_runs_to_the_end() {
        let text = Text::new("ab\nc😀d\nend");
        let length = text.len_utf16();
        assert_eq!(line_range(&text, 0, length), Some(0..3));
        assert_eq!(line_range(&text, 1, length), Some(3..8), "the emoji takes two units");
        assert_eq!(line_range(&text, 2, length), Some(8..11));
        assert_eq!(line_range(&text, 3, length), None);
    }

    #[test]
    fn a_span_is_cut_to_its_line() {
        assert_eq!(part(10..20, 2, 5), Some(12..15));
        assert_eq!(part(10..20, 8, 30), Some(18..20), "a span past the line's end");
        assert_eq!(part(10..20, 12, 15), None, "a span beyond the line");
        assert_eq!(part(10..20, 4, 4), None, "an empty span");
    }
}
