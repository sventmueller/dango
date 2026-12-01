//! Underlines and strike lines (F8): the kinds of underline, which cells carry which, and how each is drawn.

use objc2_core_foundation::CGRect;
use objc2_core_graphics::CGContext;
use term_session::{Cell, CellFlags, Point};

use crate::render::{Canvas, INSET_Y, Metrics, rect};

/// The kinds of underline a cell can carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stroke {
    /// One line.
    Single,
    /// Two lines.
    Double,
    /// A wave.
    Curly,
    /// Dots.
    Dotted,
    /// Dashes.
    Dashed,
}

impl Stroke {
    /// The length after which a dotted or dashed line repeats, for a line `width` thick.
    pub fn period(self, width: f64) -> Option<f64> {
        match self {
            Stroke::Dotted => Some(2.0 * width),
            Stroke::Dashed => Some(5.0 * width),
            Stroke::Single | Stroke::Double | Stroke::Curly => None,
        }
    }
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
pub(crate) fn decorations(canvas: &mut impl Canvas, m: &Metrics, line: usize, row: &[Cell]) {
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

/// Strokes an underline of `kind` across `area` with its top at `y` in the context's colour; dotted and dashed lines
/// start `phase` into their pattern.
pub fn draw_underline(ctx: &CGContext, m: &Metrics, kind: Stroke, area: CGRect, y: f64, phase: f64) {
    let (x, width, t) = (area.origin.x, area.size.width, m.stroke);
    let c = Some(ctx);
    match kind {
        Stroke::Single => CGContext::fill_rect(c, rect(x, y, width, t)),
        Stroke::Double => {
            let below = (y + 2.0 * t).min(area.origin.y + area.size.height - t);
            CGContext::fill_rect(c, rect(x, below - 2.0 * t, width, t));
            CGContext::fill_rect(c, rect(x, below, width, t));
        }
        Stroke::Dotted | Stroke::Dashed => {
            let pattern = if kind == Stroke::Dotted {
                [t, t]
            } else {
                [3.0 * t, 2.0 * t]
            };
            CGContext::save_g_state(c);
            CGContext::set_line_width(c, t);
            // SAFETY: The pattern holds the two lengths passed.
            unsafe { CGContext::set_line_dash(c, phase, pattern.as_ptr(), 2) };
            CGContext::begin_path(c);
            CGContext::move_to_point(c, x, y + t / 2.0);
            CGContext::add_line_to_point(c, x + width, y + t / 2.0);
            CGContext::stroke_path(c);
            CGContext::restore_g_state(c);
        }
        Stroke::Curly => {
            let wave = (m.cell_width / 2.0).max(2.0);
            let height = (2.0 * t).max(1.5);
            CGContext::set_line_width(c, t);
            CGContext::begin_path(c);
            CGContext::move_to_point(c, x, y + height / 2.0);
            let mut from = x;
            let mut up = true;
            while from < x + width {
                let to = (from + wave).min(x + width);
                let peak = if up { y - height / 2.0 } else { y + height * 1.5 };
                CGContext::add_quad_curve_to_point(c, (from + to) / 2.0, peak, to, y + height / 2.0);
                from = to;
                up = !up;
            }
            CGContext::stroke_path(c);
        }
    }
}
