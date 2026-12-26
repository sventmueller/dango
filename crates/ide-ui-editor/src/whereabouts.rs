//! Where the user is in an editor, for one of the same file that opens after this one closed (docs/phase-38.md, E563).

use std::ops::Range;

use ide_document::Text;
use objc2_foundation::{NSPoint, NSRange};

use crate::view::EditorTextView;

/// The selection of an editor and the start of the first line on screen, in UTF-16 code units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whereabouts {
    selection: Range<usize>,
    top: usize,
}

/// Where the user is in `view` now.
pub fn whereabouts(view: &EditorTextView) -> Whereabouts {
    let selected = view.selectedRange();
    let top = crate::place::top_byte(view).and_then(|byte| view.document().text().byte_to_utf16(byte).ok());
    Whereabouts {
        selection: selected.location..selected.location + selected.length,
        top: top.unwrap_or(0),
    }
}

/// Selects in `view` what was selected at `place` and scrolls to the line that was the first on screen there, as far
/// as the text still reaches.
pub fn return_to(view: &EditorTextView, place: &Whereabouts) {
    let (selection, top) = {
        let document = view.document();
        let text = document.text();
        let top = text.utf16_to_byte(standing(text, place.top)).ok();
        (
            standing(text, place.selection.start)..standing(text, place.selection.end),
            top.filter(|byte| *byte > 0),
        )
    };
    view.setSelectedRange(NSRange::new(selection.start, selection.len()));
    let Some(top) = top else { return };
    // An editor its tab just got has no size yet, on which the place of a line depends.
    if let Some(window) = view.window() {
        window.layoutIfNeeded();
    }
    let y = if view.document().is_large() {
        crate::place::byte_y_near(view, top)
    } else {
        crate::place::byte_y(view, top)
    };
    if let Some(y) = y {
        view.scrollPoint(NSPoint::new(view.visibleRect().origin.x, y));
    }
}

/// The offset nearest before `at` where a cursor can stand in `text`, which may have changed since: not in a character
/// nor in a line break.
fn standing(text: &Text, at: usize) -> usize {
    let at = at.min(text.len_utf16());
    let byte = text
        .utf16_to_byte(at)
        .or_else(|_| text.utf16_to_byte(at.saturating_sub(1)))
        .unwrap_or(0);
    let content = text.line_content(text.line_of(byte));
    let byte = content.map_or(byte, |content| byte.min(content.end));
    text.byte_to_utf16(byte).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_stands_neither_in_a_character_nor_in_a_line_break() {
        let text = Text::new("aä😀\r\nb");
        let stands: Vec<usize> = (0..=9).map(|at| standing(&text, at)).collect();
        assert_eq!(stands, [0, 1, 2, 2, 4, 4, 6, 7, 7, 7]);
        assert_eq!(standing(&Text::new(""), 5), 0);
        assert_eq!(standing(&Text::new("a\n"), 5), 2);
    }
}
