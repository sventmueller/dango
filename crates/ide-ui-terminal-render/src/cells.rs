//! The cells of a line on the canvas: their backgrounds, the selection over them, the text and its lines (F30).

use ide_terminal::{Cell, CellFlags, Highlight, Point, Rgb, Snapshot};

use crate::boxdraw::Pen;
use crate::canvas::Canvas;
use crate::face::Face;
use crate::fonts::{FACES, Fonts};
use crate::metrics::{INSET_Y, Metrics, rect};
use crate::palette::Theme;
use crate::shaped_text;
use crate::underline::Stroke;

/// Line `line` of `screen`: backgrounds, the selection over them, the text and its decorations; on the GPU the quads
/// of a line that did not change are kept from the frame before.
pub fn paint_line(canvas: &mut impl Canvas, fonts: &Fonts, theme: &Theme, screen: &Snapshot, line: usize, width: f64) {
    let m = fonts.metrics;
    if let Some(row) = screen.rows.get(line) {
        backgrounds(canvas, &m, screen.background, line, row, width);
        if let Some((from, to)) = selected_columns(screen, line) {
            let area = m.cell_rect(Point { line, column: from }, to + 1 - from);
            canvas.fill(theme.selection, 1.0, area);
        }
        text(canvas, (fonts, theme, &screen.glyphs.0), line, row, 0..row.len(), None);
        decorations(canvas, &m, line, row);
    }
}

/// The selected columns of line `line`, first to last.
pub fn selected_columns(screen: &Snapshot, line: usize) -> Option<(usize, usize)> {
    let row = screen.rows.get(line)?;
    screen.selection.and_then(|s| selected(&s, line, row.len()))
}

/// The selected columns of `line`, first and last.
fn selected(selection: &Highlight, line: usize, columns: usize) -> Option<(usize, usize)> {
    if line < selection.start.line || line > selection.end.line || columns == 0 {
        return None;
    }
    if selection.block {
        let (a, b) = (selection.start.column, selection.end.column);
        return Some((a.min(b), a.max(b).min(columns - 1)));
    }
    let from = if line == selection.start.line {
        selection.start.column
    } else {
        0
    };
    let to = if line == selection.end.line {
        selection.end.column.min(columns - 1)
    } else {
        columns - 1
    };
    (from <= to).then_some((from, to))
}

/// Cell backgrounds other than the screen's, the outer ones reaching to the edges of the view.
fn backgrounds(canvas: &mut impl Canvas, m: &Metrics, default: Rgb, line: usize, row: &[Cell], width: f64) {
    let mut start = 0;
    while start < row.len() {
        let bg = row[start].bg;
        let end = (start..row.len()).find(|&i| row[i].bg != bg).unwrap_or(row.len());
        if bg != default {
            let mut area = m.cell_rect(Point { line, column: start }, end - start);
            if start == 0 {
                area.size.width += area.origin.x;
                area.origin.x = 0.0;
            }
            if end == row.len() {
                area.size.width = (width - area.origin.x).max(area.size.width);
            }
            canvas.fill(bg, 1.0, area);
        }
        start = end;
    }
}

/// The text of `columns` of `row`, in `color` if given, else each cell's own kept readable on its background.
pub(crate) fn text(
    canvas: &mut impl Canvas,
    (fonts, theme, glyphs): (&Fonts, &Theme, &ide_terminal::glyph::Glossary),
    line: usize,
    row: &[Cell],
    columns: std::ops::Range<usize>,
    color: Option<Rgb>,
) {
    let m = fonts.metrics;
    let baseline = INSET_Y + line as f64 * m.cell_height + m.baseline;
    let mut shaped_to = columns.start;
    for column in columns.clone() {
        if column < shaped_to {
            continue;
        }
        if fonts.shapes() {
            let run = shaped_text::Run { line, baseline, color };
            if let Some(end) = run.draw(canvas, fonts, theme, row, column..columns.end) {
                shaped_to = end;
                continue;
            }
        }
        let Some(cell) = row.get(column) else { break };
        if cell.flags.contains(CellFlags::WIDE_SPACER)
            || cell.flags.contains(CellFlags::HIDDEN)
            || (cell.zero_width.is_empty() && (cell.ch == ' ' || cell.ch == '\0'))
        {
            continue;
        }
        let fg = color.unwrap_or_else(|| theme.readable(cell.fg, cell.bg));
        let cells = if cell.flags.contains(CellFlags::WIDE) { 2 } else { 1 };
        let area = m.cell_rect(Point { line, column }, cells);
        let face = Face::of(cell.flags);
        if let Some(glyph) = registration(glyphs, cell.ch) {
            // Two cells where it asks for them and the next is blank and on the line (§8.5.2).
            let next_blank = row
                .get(column + 1)
                .is_some_and(|next| next.ch == ' ' && next.zero_width.is_empty());
            let span = if glyph.width == 2 && cells == 1 && next_blank {
                m.cell_rect(Point { line, column }, 2)
            } else {
                area
            };
            canvas.registered(glyph, span, baseline, fg);
            continue;
        }
        if cell.zero_width.is_empty() {
            let pen = Pen {
                rect: area,
                scale: m.scale,
                light: m.stroke,
            };
            if canvas.boxdraw(cell.ch, &pen, fg) {
                continue;
            }
            if let Some(glyph) = fonts.glyph(cell.ch, face) {
                let offset = if glyph.font >= FACES && glyph.advance < area.size.width {
                    (area.size.width - glyph.advance) / 2.0
                } else {
                    0.0
                };
                canvas.glyph(glyph, area.origin.x + offset, baseline, fg);
                continue;
            }
        }
        let cluster: String = std::iter::once(cell.ch)
            .chain(cell.zero_width.iter().copied())
            .collect();
        let width = canvas.measure(&cluster, face);
        let offset = ((area.size.width - width) / 2.0).max(0.0);
        canvas.line(&cluster, face, area.origin.x + offset, baseline, fg);
    }
}

/// The glyph a program registered for `c`; only the registration block is looked up, so other text costs no hashing.
fn registration(glyphs: &ide_terminal::glyph::Glossary, c: char) -> Option<&ide_terminal::glyph::Glyph> {
    if !ide_terminal::glyph::registrable(c) {
        return None;
    }
    glyphs.get(&c).map(AsRef::as_ref)
}

fn underline_of(flags: CellFlags) -> Option<Stroke> {
    [
        (CellFlags::UNDERCURL, Stroke::Curly),
        (CellFlags::DOUBLE_UNDERLINE, Stroke::Double),
        (CellFlags::DOTTED_UNDERLINE, Stroke::Dotted),
        (CellFlags::DASHED_UNDERLINE, Stroke::Dashed),
        (CellFlags::UNDERLINE, Stroke::Single),
    ]
    .into_iter()
    .find(|(flag, _)| flags.contains(*flag))
    .map(|(_, stroke)| stroke)
}

/// Underlines and strike lines, each run of cells that share one drawn at once.
fn decorations(canvas: &mut impl Canvas, m: &Metrics, line: usize, row: &[Cell]) {
    let top = INSET_Y + line as f64 * m.cell_height;
    let baseline = top + m.baseline;
    let mut column = 0;
    while column < row.len() {
        let cell = &row[column];
        let underline = underline_of(cell.flags).map(|kind| (kind, cell.underline_color.unwrap_or(cell.fg)));
        let strike = cell.flags.contains(CellFlags::STRIKETHROUGH).then_some(cell.fg);
        let same = |other: &Cell| {
            underline_of(other.flags).map(|kind| (kind, other.underline_color.unwrap_or(other.fg))) == underline
                && other.flags.contains(CellFlags::STRIKETHROUGH).then_some(other.fg) == strike
        };
        let end = (column + 1..row.len()).find(|&i| !same(&row[i])).unwrap_or(row.len());
        let area = m.cell_rect(Point { line, column }, end - column);
        if let Some(color) = strike {
            let y = m.snap(baseline - m.strike - m.stroke / 2.0);
            canvas.fill(color, 1.0, rect(area.origin.x, y, area.size.width, m.stroke));
        }
        if let Some((kind, color)) = underline {
            canvas.underline(kind, area, baseline + m.underline, color);
        }
        column = end;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn selections_cover_the_right_columns_of_each_line() {
        let at = |line, column| Point { line, column };
        let flowing = Highlight {
            start: at(1, 5),
            end: at(3, 2),
            block: false,
        };
        assert_eq!(selected(&flowing, 0, 80), None);
        assert_eq!(selected(&flowing, 1, 80), Some((5, 79)));
        assert_eq!(selected(&flowing, 2, 80), Some((0, 79)));
        assert_eq!(selected(&flowing, 3, 80), Some((0, 2)));
        let block = Highlight {
            start: at(1, 9),
            end: at(2, 4),
            block: true,
        };
        assert_eq!(selected(&block, 2, 80), Some((4, 9)));
    }

    #[test]
    fn only_codepoints_of_the_registration_block_look_up_a_registered_glyph() {
        use ide_terminal::glyph::{Align, Foreground, Frame, Glyph, Size};
        let glyph = |id| {
            std::sync::Arc::new(Glyph {
                id,
                width: 1,
                frame: Frame::View {
                    view: [0.0, 0.0, 24.0, 24.0],
                    size: Size::Contain,
                    align: (Align::Center, Align::Center),
                },
                layers: Vec::new(),
                foreground: Foreground::Only,
            })
        };
        // The protocol registers only the block, so 'a' stands for whatever text would cost a lookup.
        let glossary = std::sync::Arc::new(HashMap::from([('a', glyph(1)), ('\u{100000}', glyph(2))]));
        assert_eq!(registration(&glossary, '\u{100000}').map(|glyph| glyph.id), Some(2));
        assert!(registration(&glossary, 'a').is_none());
    }
}
