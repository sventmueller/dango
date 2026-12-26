//! The command typed at the prompt in its colours (F92), drawn over the shell's own text where the shell left it in the
//! text's colour, so a shell that colours its line itself keeps its colours.

use ide_terminal::{Cell, CellFlags, Point, Snapshot};

use crate::canvas::{Canvas, Overlay};
use crate::cells::selected_columns;
use crate::face::Face;
use crate::fonts::Fonts;
use crate::palette::Theme;
use crate::tint::{colour, error};
use crate::underline::Stroke;

/// The cells from `start` up to `cursor`, each once per character it holds as the typed text counts them.
pub(crate) fn cells(screen: &Snapshot, start: Point, cursor: Point) -> Vec<(Point, &Cell)> {
    let mut found = Vec::new();
    for line in start.line..=cursor.line {
        let Some(row) = screen.rows.get(line) else { break };
        let from = if line == start.line { start.column } else { 0 };
        let to = if line == cursor.line {
            cursor.column.min(row.len())
        } else {
            row.len()
        };
        for (column, cell) in row.iter().enumerate().take(to).skip(from) {
            if !cell.flags.contains(CellFlags::WIDE_SPACER) {
                found.extend(std::iter::repeat_n(
                    (Point { line, column }, cell),
                    1 + cell.zero_width.len(),
                ));
            }
        }
    }
    found
}

/// Draws the parts of `overlay`'s tint over the typed text, while the cursor is where they were found for.
pub(crate) fn paint(canvas: &mut impl Canvas, fonts: &Fonts, theme: &Theme, screen: &Snapshot, overlay: &Overlay) {
    let Some(tint) = overlay.tint else { return };
    if screen.display_offset != 0 || screen.cursor.point != tint.cursor || tint.start > tint.cursor {
        return;
    }
    let m = fonts.metrics;
    let cells = cells(screen, tint.start, tint.cursor);
    let selected = |point: Point| {
        selected_columns(screen, point.line).is_some_and(|(from, to)| (from..=to).contains(&point.column))
    };
    for span in &tint.spans {
        let covered = cells
            .get(span.chars.start.min(cells.len())..span.chars.end.min(cells.len()))
            .unwrap_or_default();
        if let Some(kind) = span.kind {
            for &(point, cell) in covered.chunk_by(|a, b| a.0 == b.0).filter_map(<[_]>::first) {
                if cell.fg != theme.palette.foreground || cell.flags.contains(CellFlags::HIDDEN) || selected(point) {
                    continue;
                }
                let area = m.cell_rect(point, width(cell));
                canvas.fill(cell.bg, 1.0, area);
                let mut text = String::from(cell.ch);
                text.extend(&cell.zero_width);
                let baseline = area.origin.y + m.baseline;
                canvas.line(
                    &text,
                    Face::of(cell.flags),
                    area.origin.x,
                    baseline,
                    colour(theme, kind),
                );
            }
        }
        if span.unknown {
            for run in covered.chunk_by(|a, b| a.0.line == b.0.line) {
                let (Some(&(first, _)), Some(&(last, cell))) = (run.first(), run.last()) else {
                    continue;
                };
                let area = m.cell_rect(first, last.column + width(cell) - first.column);
                let baseline = area.origin.y + m.baseline;
                canvas.underline(Stroke::Dashed, area, baseline + m.underline, error(theme));
            }
        }
    }
}

fn width(cell: &Cell) -> usize {
    if cell.flags.contains(CellFlags::WIDE) { 2 } else { 1 }
}
