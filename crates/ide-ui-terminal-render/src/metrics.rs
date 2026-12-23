//! The cell a screen is drawn in, and where the cells lie in the view.

use ide_terminal::Point;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

/// The space between the cells and the left and right edges of the view.
pub const INSET_X: f64 = 8.0;

/// The space between the cells and the top and bottom edges of the view.
pub const INSET_Y: f64 = 6.0;

pub fn rect(x: f64, y: f64, width: f64, height: f64) -> CGRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(width, height))
}

/// The part of `a` inside `b`, empty where they do not meet.
pub fn intersect(a: CGRect, b: CGRect) -> CGRect {
    let left = a.origin.x.max(b.origin.x);
    let top = a.origin.y.max(b.origin.y);
    let right = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let bottom = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    rect(left, top, (right - left).max(0.0), (bottom - top).max(0.0))
}

/// `value` as a count, cut to `0..=max`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to the target's range first"
)]
pub fn clamp_to(value: f64, max: usize) -> usize {
    if value.is_nan() {
        return 0;
    }
    value.clamp(0.0, max as f64) as usize
}

/// The size of a cell and where in it the text sits, in points rounded to the screen's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub cell_width: f64,
    pub cell_height: f64,
    /// The baseline below the top of a cell.
    pub baseline: f64,
    /// The top of an underline below the baseline.
    pub(crate) underline: f64,
    /// The width of underlines, strike lines and light frame lines.
    pub stroke: f64,
    /// The middle of a strike line above the baseline.
    pub(crate) strike: f64,
    /// Device pixels per point.
    pub scale: f64,
}

impl Metrics {
    pub(crate) fn snap(&self, value: f64) -> f64 {
        (value * self.scale).round() / self.scale
    }

    /// The cells from `point` on, `cells` wide.
    pub fn cell_rect(&self, point: Point, cells: usize) -> CGRect {
        rect(
            INSET_X + point.column as f64 * self.cell_width,
            INSET_Y + point.line as f64 * self.cell_height,
            self.cell_width * cells as f64,
            self.cell_height,
        )
    }

    /// The band of `line` across the whole view.
    pub fn line_rect(&self, line: usize, width: f64) -> CGRect {
        rect(0.0, INSET_Y + line as f64 * self.cell_height, width, self.cell_height)
    }

    /// The column and line at `x`, `y`, as fractions; outside the cells they run below 0 or past the last.
    pub fn position(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - INSET_X) / self.cell_width, (y - INSET_Y) / self.cell_height)
    }

    /// The columns and lines that fit into `width` × `height`.
    pub fn fit(&self, width: f64, height: f64) -> (u16, u16) {
        let columns = clamp_to(
            ((width - 2.0 * INSET_X) / self.cell_width).floor(),
            usize::from(u16::MAX),
        );
        let lines = clamp_to(
            ((height - 2.0 * INSET_Y) / self.cell_height).floor(),
            usize::from(u16::MAX),
        );
        (
            u16::try_from(columns).unwrap_or(u16::MAX).max(2),
            u16::try_from(lines).unwrap_or(u16::MAX).max(1),
        )
    }

    /// A length in points as whole device pixels, as the PTY reports cell sizes.
    pub fn pixels(&self, points: f64) -> u16 {
        u16::try_from(clamp_to((points * self.scale).round(), usize::from(u16::MAX))).unwrap_or(u16::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_from_points_stay_in_range() {
        assert_eq!(clamp_to(-3.0, 10), 0);
        assert_eq!(clamp_to(4.7, 10), 4);
        assert_eq!(clamp_to(99.0, 10), 10);
        assert_eq!(clamp_to(f64::NAN, 10), 0);
    }
}
