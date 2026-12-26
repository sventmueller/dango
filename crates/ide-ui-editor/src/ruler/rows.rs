//! The lines beside which the column draws, with their places in the editor.

use objc2_app_kit::NSTextLayoutFragment;

use crate::view::EditorTextView;

/// A line's place beside the text: its number from 1, and its top and height in the editor's coordinates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    pub(crate) line: usize,
    pub(crate) y: f64,
    pub(crate) height: f64,
}

/// The rows of the lines on screen in `editor`, top to bottom.
pub(crate) fn rows(editor: &EditorTextView) -> Vec<Row> {
    let visible = editor.visibleRect();
    let (top, bottom) = (visible.origin.y, visible.origin.y + visible.size.height);
    rows_of(editor, &crate::viewport::seen(editor), top, bottom)
}

/// The rows that reach into the heights `top..=bottom` of `editor`, which may lie off screen where the column draws
/// ahead; heights more than a few screens away are left out.
pub(super) fn rows_between(editor: &EditorTextView, top: f64, bottom: f64) -> Vec<Row> {
    let visible = editor.visibleRect();
    // AppKit draws a scrolled document only a little beyond the screen; laying out more of a long text would stall.
    let reach = visible.size.height.max(1.0) * 3.0;
    let top = top.max(visible.origin.y - reach);
    let bottom = bottom.min(visible.origin.y + visible.size.height + reach);
    if top > bottom {
        return Vec::new();
    }
    rows_of(editor, &crate::viewport::seen_between(editor, top, bottom), top, bottom)
}

/// The lines, from 0, that `rows` hold.
pub(super) fn lines_of(rows: &[&[Row]]) -> std::ops::Range<usize> {
    let first = rows
        .iter()
        .filter_map(|rows| rows.first())
        .map(|row| row.line - 1)
        .min();
    let last = rows.iter().filter_map(|rows| rows.last()).map(|row| row.line).max();
    first.unwrap_or(0)..last.unwrap_or(0)
}

/// The rows of `seen`'s fragments within `top..=bottom`, top to bottom; TextKit lays out no paragraph for an empty
/// text, whose only line takes its height from the font.
fn rows_of(editor: &EditorTextView, seen: &crate::held::viewport::Seen, top: f64, bottom: f64) -> Vec<Row> {
    let last_line = editor.document().text().line_count();
    let mut rows = Vec::new();
    for (place, fragment) in seen.within(top, bottom) {
        let line = place.line + 1;
        let mut row = Row {
            line,
            y: place.rect.origin.y,
            height: place.rect.size.height,
        };
        let after = (place.ends_text && line < last_line).then(|| row_after(fragment, &mut row, last_line));
        crate::viewport::skip_lead(fragment, &mut row.y, &mut row.height);
        rows.extend(std::iter::once(row).chain(after));
    }
    if rows.is_empty() && editor.document().text().len_utf16() == 0 {
        let height = editor
            .font()
            .map_or(0.0, |font| (font.ascender() - font.descender() + font.leading()).ceil());
        rows.push(Row {
            line: 1,
            y: editor.textContainerOrigin().y,
            height,
        });
    }
    rows
}

/// The row of the empty line after a final line break, which TextKit lays out as the last line of `fragment`, the
/// text's last paragraph, not as a paragraph of its own; `row`, the paragraph's, is cut to end where it begins.
fn row_after(fragment: &NSTextLayoutFragment, row: &mut Row, line: usize) -> Row {
    let lines = crate::viewport::line_fragments(fragment);
    let last = lines.as_ref().and_then(|lines| lines.lastObject());
    match last {
        Some(last) if last.characterRange().length == 0 && lines.as_ref().is_some_and(|lines| lines.count() > 1) => {
            let bounds = last.typographicBounds();
            row.height = bounds.origin.y;
            Row {
                line,
                y: row.y + bounds.origin.y,
                height: bounds.size.height,
            }
        }
        _ => {
            let height = last.map_or(row.height, |last| last.typographicBounds().size.height);
            Row {
                line,
                y: row.y + row.height,
                height,
            }
        }
    }
}
