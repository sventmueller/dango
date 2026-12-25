//! Drawing a terminal screen: line by line its cells, and on top the cursor and text an input method is composing, onto
//! a canvas that is either Core Graphics or the GPU's quads (`gpu`).

use ide_terminal::{CursorShape, Point, Rgb, Snapshot};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::{CGContext, CGGlyph};

use crate::bitmap::bitmap;
use crate::boxdraw::{self, Pen};
use crate::cells::text;
use crate::palette::Theme;

pub use crate::canvas::{Canvas, Overlay};
pub use crate::cells::{paint_line, selected_columns};
pub use crate::drawing::{draw_line, fill, line_of, line_width, set_color, show_glyphs};
pub use crate::face::Face;
pub use crate::fonts::{Fonts, Glyph, covers};
pub use crate::metrics::{INSET_X, INSET_Y, Metrics, clamp_to, intersect, rect};
pub use crate::underline::{Stroke, draw_underline};

/// Glyphs in one font, colour and baseline, drawn with one call.
struct Batch {
    font: usize,
    color: Rgb,
    baseline: f64,
    glyphs: Vec<CGGlyph>,
    positions: Vec<CGPoint>,
}

/// Draws straight into a Core Graphics context, as `drawRect:` and pictures of the view do.
pub struct CgCanvas<'a> {
    ctx: &'a CGContext,
    fonts: &'a Fonts,
    batch: Option<Batch>,
}

impl CgCanvas<'_> {
    fn flush(&mut self) {
        let Some(batch) = self.batch.take() else { return };
        let font = self.fonts.font(batch.font);
        set_color(self.ctx, batch.color, 1.0);
        show_glyphs(self.ctx, &font, &batch.glyphs, &batch.positions, batch.baseline);
    }
}

impl Drop for CgCanvas<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

impl Canvas for CgCanvas<'_> {
    fn fill(&mut self, color: Rgb, alpha: f64, area: CGRect) {
        self.flush();
        set_color(self.ctx, color, alpha);
        CGContext::fill_rect(Some(self.ctx), area);
    }

    fn glyph(&mut self, glyph: Glyph, x: f64, baseline: f64, color: Rgb) {
        let position = CGPoint::new(x, 0.0);
        if let Some(open) = &mut self.batch
            && open.font == glyph.font
            && open.color == color
            && (open.baseline - baseline).abs() < f64::EPSILON
        {
            open.glyphs.push(glyph.glyph);
            open.positions.push(position);
            return;
        }
        self.flush();
        self.batch = Some(Batch {
            font: glyph.font,
            color,
            baseline,
            glyphs: vec![glyph.glyph],
            positions: vec![position],
        });
    }

    fn boxdraw(&mut self, c: char, pen: &Pen, color: Rgb) -> bool {
        if !boxdraw::covers(c) {
            return false;
        }
        self.flush();
        set_color(self.ctx, color, 1.0);
        boxdraw::draw(self.ctx, c, pen)
    }

    fn registered(&mut self, glyph: &ide_terminal::glyph::Glyph, span: CGRect, baseline: f64, color: Rgb) {
        self.flush();
        crate::glyph_art::draw(self.ctx, glyph, span, baseline, color);
    }

    fn measure(&mut self, text: &str, face: Face) -> f64 {
        line_width(&line_of(self.fonts, text, face))
    }

    fn line(&mut self, text: &str, face: Face, x: f64, baseline: f64, color: Rgb) {
        self.flush();
        draw_line(self.ctx, &line_of(self.fonts, text, face), x, baseline, color);
    }

    fn underline(&mut self, kind: Stroke, area: CGRect, y: f64, color: Rgb) {
        self.flush();
        set_color(self.ctx, color, 1.0);
        draw_underline(self.ctx, &self.fonts.metrics, kind, area, y, 0.0);
    }
}

/// Draws the lines of `screen` that meet `dirty` with Core Graphics, and over them what `overlay` adds.
pub fn draw(ctx: &CGContext, fonts: &Fonts, theme: &Theme, screen: &Snapshot, overlay: &Overlay, dirty: CGRect) {
    if screen.camera.0.kind != ide_terminal::ratty::CameraKind::Flat {
        return draw_3d(ctx, (fonts, theme), screen, overlay, dirty);
    }
    let mut canvas = CgCanvas {
        ctx,
        fonts,
        batch: None,
    };
    if screen.images.0.is_empty() && screen.objects.0.is_empty() {
        return paint(&mut canvas, fonts, theme, screen, overlay, dirty);
    }
    canvas.fill(screen.background, theme.ground, dirty);
    crate::images::draw_with_core_graphics(ctx, &fonts.metrics, screen, true);
    paint_over(&mut canvas, fonts, theme, screen, overlay, dirty);
    crate::images::draw_with_core_graphics(ctx, &fonts.metrics, screen, false);
    drop(canvas);
    crate::objects::draw_with_core_graphics(ctx, &fonts.metrics, screen);
}

/// Draws `screen` in 3D into `ctx`, a flipped context in points: the frame as it shows flat, laid on the surface.
fn draw_3d(ctx: &CGContext, (fonts, theme): (&Fonts, &Theme), screen: &Snapshot, overlay: &Overlay, dirty: CGRect) {
    CgCanvas {
        ctx,
        fonts,
        batch: None,
    }
    .fill(screen.background, theme.ground, dirty);
    let m = fonts.metrics;
    let bounds = rect(
        0.0,
        0.0,
        2.0 * INSET_X + screen.columns as f64 * m.cell_width,
        2.0 * INSET_Y + screen.lines as f64 * m.cell_height,
    );
    let size = (
        clamp_to(bounds.size.width * m.scale, 8192),
        clamp_to(bounds.size.height * m.scale, 8192),
    );
    let mut flat = screen.clone();
    flat.camera = ide_terminal::snapshot::Viewpoint::default();
    let Some(pixels) = bitmap(size.0, size.1, m.scale, (0.0, 0.0), &|c| {
        draw(c, fonts, theme, &flat, overlay, bounds);
    }) else {
        return;
    };
    crate::surface_draw::draw_with_core_graphics(ctx, pixels, size, bounds, &screen.camera.0, screen.background);
}

/// Paints the lines of `screen` that meet `dirty` onto `canvas`, and over them what `overlay` adds.
pub fn paint(
    canvas: &mut impl Canvas,
    fonts: &Fonts,
    theme: &Theme,
    screen: &Snapshot,
    overlay: &Overlay,
    dirty: CGRect,
) {
    canvas.fill(screen.background, theme.ground, dirty);
    paint_over(canvas, fonts, theme, screen, overlay, dirty);
}

/// The lines of `screen` that meet `dirty` and the overlay, over a background already filled.
fn paint_over(
    canvas: &mut impl Canvas,
    fonts: &Fonts,
    theme: &Theme,
    screen: &Snapshot,
    overlay: &Overlay,
    dirty: CGRect,
) {
    let m = fonts.metrics;
    let width = dirty.origin.x + dirty.size.width;
    let (_, top) = m.position(0.0, dirty.origin.y);
    let (_, bottom) = m.position(0.0, dirty.origin.y + dirty.size.height);
    // The glyphs of the lines next to `dirty` may reach into it.
    let first = clamp_to(top.floor(), screen.lines).saturating_sub(1);
    let last = (clamp_to(bottom.ceil(), screen.lines) + 1).min(screen.lines);
    for line in first..last {
        paint_line(canvas, fonts, theme, screen, line, width);
    }
    paint_overlay(canvas, fonts, theme, screen, overlay, dirty);
}

/// What lies over the lines: the line after the program ended, the cursor, composed text and the bell's flash.
pub fn paint_overlay(
    canvas: &mut impl Canvas,
    fonts: &Fonts,
    theme: &Theme,
    screen: &Snapshot,
    overlay: &Overlay,
    dirty: CGRect,
) {
    let m = fonts.metrics;
    if let Some((line, words)) = overlay.final_line {
        let x = m.cell_rect(Point { line, column: 0 }, 1).origin.x;
        let baseline = INSET_Y + line as f64 * m.cell_height + m.baseline;
        canvas.line(words, Face::Regular, x, baseline, theme.palette.foreground.dim());
    } else if overlay.marked.is_empty() {
        crate::tinted::paint(canvas, fonts, theme, screen, overlay);
        cursor(canvas, fonts, theme, screen, overlay);
        crate::ghost::paint(canvas, fonts, theme, screen, overlay);
    }
    marked(canvas, fonts, theme, screen, overlay.marked);
    if overlay.flash {
        canvas.fill(theme.palette.foreground, 0.12, dirty);
    }
}

fn cursor(canvas: &mut impl Canvas, fonts: &Fonts, theme: &Theme, screen: &Snapshot, overlay: &Overlay) {
    let at = screen.cursor;
    if !at.visible || overlay.hide_cursor || (overlay.focused && !overlay.cursor_on) {
        return;
    }
    let m = fonts.metrics;
    let color = theme.palette.cursor.unwrap_or(theme.palette.foreground);
    let area = m.cell_rect(at.point, if at.wide { 2 } else { 1 });
    let shape = if overlay.focused {
        at.shape
    } else {
        CursorShape::HollowBlock
    };
    let bar = m.snap((m.cell_width / 8.0).max(1.0)).max(1.0 / m.scale);
    let (x, y, w, h, s) = (
        area.origin.x,
        area.origin.y,
        area.size.width,
        area.size.height,
        m.stroke,
    );
    match shape {
        CursorShape::Block => {
            canvas.fill(color, 1.0, area);
            if let Some(row) = screen.rows.get(at.point.line) {
                let behind = row.get(at.point.column).map_or(screen.background, |cell| cell.bg);
                let column = at.point.column;
                text(
                    canvas,
                    (fonts, theme, &screen.glyphs.0),
                    at.point.line,
                    row,
                    column..column + 1,
                    Some(behind),
                );
            }
        }
        CursorShape::HollowBlock => {
            for side in [
                rect(x, y, w, s),
                rect(x, y + h - s, w, s),
                rect(x, y + s, s, h - 2.0 * s),
                rect(x + w - s, y + s, s, h - 2.0 * s),
            ] {
                canvas.fill(color, 1.0, side);
            }
        }
        CursorShape::Beam => canvas.fill(color, 1.0, rect(x, y, bar, h)),
        CursorShape::Underline => canvas.fill(color, 1.0, rect(x, y + h - bar, w, bar)),
    }
}

/// Text an input method is composing, on the screen's background at the cursor and underlined.
fn marked(canvas: &mut impl Canvas, fonts: &Fonts, theme: &Theme, screen: &Snapshot, text: &str) {
    if text.is_empty() {
        return;
    }
    let m = fonts.metrics;
    let area = m.cell_rect(screen.cursor.point, 1);
    let width = canvas.measure(text, Face::Regular).max(m.cell_width);
    canvas.fill(
        screen.background,
        1.0,
        rect(area.origin.x, area.origin.y, width, area.size.height),
    );
    let baseline = area.origin.y + m.baseline;
    canvas.line(text, Face::Regular, area.origin.x, baseline, theme.palette.foreground);
    canvas.fill(
        theme.palette.foreground,
        1.0,
        rect(area.origin.x, baseline + m.underline, width, m.stroke),
    );
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
