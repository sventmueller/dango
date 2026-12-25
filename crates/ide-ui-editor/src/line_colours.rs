//! What a grammar makes of the lines of an editor's text (E552), for all that draws them: the text, its font traits and
//! the minimap.

use std::ops::Range;

use ide_ui_common::paint::Code;

use crate::view::EditorTextView;

/// What the grammar makes of the columns of `line`, where its colours are shown; `None` for a line the lexer colours.
#[cfg(feature = "syntax")]
pub(crate) fn of(view: &EditorTextView, line: usize) -> Option<Vec<(Range<u32>, Code)>> {
    use objc2::DefinedClass;

    let parse = view.ivars().parse.borrow();
    let given = parse.packaged.colours.line(line);
    let spans = given.or_else(|| parse.syntax.line_colours(line))?;
    Some(spans.iter().map(|span| (span.start..span.end, span.code)).collect())
}

/// Without a grammar the lexer colours every line.
#[cfg(not(feature = "syntax"))]
pub(crate) fn of(_view: &EditorTextView, _line: usize) -> Option<Vec<(Range<u32>, Code)>> {
    None
}
