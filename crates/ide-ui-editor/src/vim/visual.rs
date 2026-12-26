//! Vim's cursor and its selection of Visual mode as a command of the menu bar on whole lines takes them and leaves
//! them, so that Visual mode goes on with the lines the command moved.

use std::ops::Range;

use ide_document::Text;
use ide_vim::Mode;
use objc2::DefinedClass;

use super::{line_column, mode, run, show, sync_copy, utf16_in};
use crate::view::EditorTextView;

/// The selection of Visual mode.
pub(crate) struct Visual {
    /// Its first and its last character, in UTF-16 units.
    pub(crate) range: Range<usize>,
    /// Whether the cursor is on the first one.
    pub(crate) backwards: bool,
}

/// The selection of `view` in Visual mode; `None` in any other mode, and when the user selected something else with the
/// mouse since.
pub(crate) fn visual(view: &EditorTextView) -> Option<Visual> {
    let (first, last, cursor) = {
        let mut state = view.ivars().vim.borrow_mut();
        let vim = state.vim.as_mut()?;
        let (first, last) = vim.selection()?;
        (first, last, vim.cursor())
    };
    let selected = view.selectedRange();
    let selected = selected.location..selected.location + selected.length;
    let range = selection_shown(view.document().text(), first, last, &selected)?;
    Some(Visual {
        range,
        backwards: cursor == first && first != last,
    })
}

/// What the editor selects for Visual mode's selection from `first` to `last`, each a line and a column of `text`: the
/// last character too.
pub(super) fn shown(text: &Text, first: (usize, usize), last: (usize, usize)) -> Range<usize> {
    let start = utf16_in(text, first);
    start..utf16_in(text, (last.0, last.1 + 1)).max(start)
}

/// The first and the last character of Visual mode's selection if the editor still selects just that, `selected`.
fn selection_shown(
    text: &Text,
    first: (usize, usize),
    last: (usize, usize),
    selected: &Range<usize>,
) -> Option<Range<usize>> {
    (shown(text, first, last) == *selected).then(|| utf16_in(text, first)..utf16_in(text, last))
}

/// The text changed and Visual mode goes on with `selection` in it.
pub(crate) fn select(view: &EditorTextView, selection: &Visual) {
    sync_copy(view);
    let (first, last) = (
        line_column(view, selection.range.start),
        line_column(view, selection.range.end),
    );
    let (anchor, cursor) = if selection.backwards {
        (last, first)
    } else {
        (first, last)
    };
    if let Some(vim) = view.ivars().vim.borrow_mut().vim.as_mut() {
        vim.set_selection(anchor, cursor);
    }
    show(view);
}

/// The text changed under Visual mode, which ends with the cursor at UTF-16 offset `at`.
pub(crate) fn leave(view: &EditorTextView, at: usize) {
    run(view, |vim| vim.keys("<Esc>"));
    let (line, column) = line_column(view, at);
    if let Some(vim) = view.ivars().vim.borrow_mut().vim.as_mut() {
        vim.set_cursor(line, column);
    }
    show(view);
    take_caret(view);
}

/// Vim's cursor goes to the caret of `view` after the text changed, in Normal mode onto the last character of a line
/// rather than behind it. In Insert mode Vim takes the text only as the mode ends.
pub(crate) fn take_caret(view: &EditorTextView) {
    if matches!(mode(view), None | Some(Mode::Insert | Mode::Replace)) {
        return;
    }
    sync_copy(view);
    if !crate::multi::extra(view).is_empty() {
        return;
    }
    let (line, column) = line_column(view, view.selectedRange().location);
    let length = {
        let document = view.document();
        let text = document.text();
        text.line_content(line)
            .map_or(0, |content| text.rope().byte_slice(content).len_chars())
    };
    if column > 0 && column >= length {
        if let Some(vim) = view.ivars().vim.borrow_mut().vim.as_mut() {
            vim.set_cursor(line, length.saturating_sub(1));
        }
        show(view);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_of_the_mouse_from_the_same_place_is_not_the_one_of_visual_mode() {
        let text = Text::new("one\ntw😀\nthree\n");
        let (first, last) = ((0, 1), (1, 2));
        assert_eq!(shown(&text, first, last), 1..8);
        assert_eq!(selection_shown(&text, first, last, &(1..8)), Some(1..6));
        for other in [1..3, 1..1, 1..12, 2..8] {
            assert_eq!(selection_shown(&text, first, last, &other), None, "{other:?}");
        }
        assert_eq!(
            shown(&text, (2, 5), (2, 5)),
            14..14,
            "an end of a line has no character"
        );
    }
}
