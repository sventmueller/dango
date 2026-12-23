//! Shaped text on the canvas: the glyphs of a run, each put in the cell of its character (F13).

use std::ops::Range;

use ide_terminal::{Cell, CellFlags, Point, Rgb};

use crate::canvas::Canvas;
use crate::face::Face;
use crate::fonts::{Fonts, Glyph};
use crate::palette::Theme;

/// Where a run of shaped text goes.
pub(crate) struct Run {
    pub(crate) line: usize,
    /// The baseline's height in the view.
    pub(crate) baseline: f64,
    /// The colour for all of it, else each cell's own.
    pub(crate) color: Option<Rgb>,
}

impl Run {
    /// Draws the run of cells that starts at `columns.start`, all in one face and of characters that shape with
    /// the terminal font, and gives the column after it; none where that first cell is none such.
    pub(crate) fn draw(
        &self,
        canvas: &mut impl Canvas,
        fonts: &Fonts,
        theme: &Theme,
        row: &[Cell],
        columns: Range<usize>,
    ) -> Option<usize> {
        let start = columns.start;
        let face = Face::of(shapable(row.get(start)?)?);
        let end = (start..columns.end.min(row.len()))
            .find(|&column| shapable(&row[column]).is_none_or(|flags| Face::of(flags) != face))
            .unwrap_or(columns.end.min(row.len()));
        let text: String = row[start..end].iter().map(|cell| cell.ch).collect();
        let shaped = fonts.shaped(&text, face)?;
        let m = fonts.metrics;
        for glyph in shaped.iter() {
            let column = start + usize::from(glyph.index);
            let cell = &row[column];
            let fg = self.color.unwrap_or_else(|| theme.readable(cell.fg, cell.bg));
            let x =
                m.cell_rect(
                    Point {
                        line: self.line,
                        column,
                    },
                    1,
                )
                .origin
                .x + f64::from(glyph.offset);
            let drawn = Glyph {
                font: face.index(),
                glyph: glyph.glyph,
                advance: m.cell_width,
            };
            canvas.glyph(drawn, x, self.baseline, fg);
        }
        Some(end)
    }
}

/// The flags of `cell` where it holds one printable ASCII character drawn in a terminal face; the rest goes cell by
/// cell, through the line drawing or the fallback fonts.
fn shapable(cell: &Cell) -> Option<CellFlags> {
    let plain = [CellFlags::WIDE, CellFlags::WIDE_SPACER, CellFlags::HIDDEN]
        .iter()
        .all(|&flag| !cell.flags.contains(flag));
    (plain && cell.zero_width.is_empty() && cell.ch.is_ascii_graphic()).then_some(cell.flags)
}
