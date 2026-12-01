//! Glyphs a program registered through the Glyph Protocol (F221), drawn with Core Graphics into the cells of their
//! character: placed as §8.5 and §8.9.3 of the protocol say, clipped to those cells, and painted layer by layer with
//! fills, strokes, clips and gradients, the foreground taken from the cell.

use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect};
use objc2_core_graphics::{
    CGColorSpace, CGContext, CGGradient, CGGradientDrawingOptions, CGLineCap, CGLineJoin, kCGColorSpaceSRGB,
};
use term_session::Rgb;
use term_session::glyph::{Align, Cap, Color, Frame, Glyph, Gradient, Join, Kind, Layer, Op, Paint, Size, Spread};

/// The most periods a repeating or reflecting gradient is laid out over.
const MOST_PERIODS: f64 = 64.0;

/// Draws `glyph` into `span`, the cells its character takes, in the flipped coordinates of `ctx`, with the text's
/// baseline at `baseline` and `fg` for the foreground.
pub(crate) fn draw(ctx: &CGContext, glyph: &Glyph, span: CGRect, baseline: f64, fg: Rgb) {
    let c = Some(ctx);
    let place = placement(&glyph.frame, span, baseline);
    CGContext::save_g_state(c);
    CGContext::clip_to_rect(c, span);
    let mut clipped = 0;
    for layer in &glyph.layers {
        let matrix = multiply(place, layer.matrix);
        if let Kind::Clip { layers, even_odd } = layer.kind {
            CGContext::save_g_state(c);
            add_path(ctx, &layer.path, matrix);
            if even_odd {
                CGContext::eo_clip(c);
            } else {
                CGContext::clip(c);
            }
            clipped = layers;
            continue;
        }
        draw_layer(ctx, layer, matrix, fg);
        if clipped > 0 {
            clipped -= 1;
            if clipped == 0 {
                CGContext::restore_g_state(c);
            }
        }
    }
    if clipped > 0 {
        CGContext::restore_g_state(c);
    }
    CGContext::restore_g_state(c);
}

/// The matrix from a glyph's coordinates to the context's for `span` and `baseline`.
fn placement(frame: &Frame, span: CGRect, baseline: f64) -> [f64; 6] {
    let (w, h) = (span.size.width, span.size.height);
    match *frame {
        Frame::Font {
            upm,
            extent: [ex, ey, aw, lh],
            declared,
            size,
            align: (horizontal, vertical),
            pad: [top, right, bottom, left],
        } => {
            let (x, y) = (span.origin.x + left * w, span.origin.y + top * h);
            let (w, h) = (w * (1.0 - left - right), h * (1.0 - top - bottom));
            let (sx, sy) = match size {
                Size::Height => (h / lh, h / lh),
                Size::Advance => (w / aw, w / aw),
                Size::Cover => ((w / aw).max(h / lh), (w / aw).max(h / lh)),
                Size::Stretch => (w / aw, h / lh),
                Size::Contain => {
                    let fit = (w / aw).min(h / lh);
                    let fit = if declared { fit } else { fit.min(w.min(h) / upm) };
                    (fit, fit)
                }
            };
            let start = x + along(horizontal, w - aw * sx);
            let ty = match vertical {
                Align::Start => y + h + ey * sy,
                Align::Center => y + h / 2.0 + (ey + lh / 2.0) * sy,
                Align::End => y + (ey + lh) * sy,
                Align::Baseline => baseline,
            };
            [sx, 0.0, 0.0, -sy, start - ex * sx, ty]
        }
        Frame::View {
            view: [vx, vy, vw, vh],
            size,
            align: (horizontal, vertical),
        } => {
            let (sx, sy) = match size {
                Size::Cover => ((w / vw).max(h / vh), (w / vw).max(h / vh)),
                Size::Stretch => (w / vw, h / vh),
                _ => ((w / vw).min(h / vh), (w / vw).min(h / vh)),
            };
            let left = span.origin.x + along(horizontal, w - vw * sx);
            let top = span.origin.y + along(vertical, h - vh * sy);
            [sx, 0.0, 0.0, sy, left - vx * sx, top - vy * sy]
        }
    }
}

/// How far into the room `spare` left over an extent goes before it, as `align` puts it.
fn along(align: Align, spare: f64) -> f64 {
    match align {
        Align::Start | Align::Baseline => 0.0,
        Align::Center => spare / 2.0,
        Align::End => spare,
    }
}

fn draw_layer(ctx: &CGContext, layer: &Layer, matrix: [f64; 6], fg: Rgb) {
    let c = Some(ctx);
    CGContext::save_g_state(c);
    match layer.kind {
        Kind::Fill { even_odd } => {
            add_path(ctx, &layer.path, matrix);
            match &layer.paint {
                Paint::Solid(colour) => {
                    let [r, g, b, a] = rgba(*colour, fg);
                    CGContext::set_rgb_fill_color(c, r, g, b, a);
                    if even_odd {
                        CGContext::eo_fill_path(c);
                    } else {
                        CGContext::fill_path(c);
                    }
                }
                paint => {
                    let bounds = CGContext::path_bounding_box(c);
                    if even_odd {
                        CGContext::eo_clip(c);
                    } else {
                        CGContext::clip(c);
                    }
                    draw_gradient(ctx, paint, matrix, bounds, fg);
                }
            }
        }
        Kind::Stroke {
            width,
            cap,
            join,
            miter,
        } => {
            CGContext::concat_ctm(c, affine(matrix));
            add_path(ctx, &layer.path, IDENTITY);
            CGContext::set_line_width(c, width);
            CGContext::set_line_cap(
                c,
                match cap {
                    Cap::Butt => CGLineCap::Butt,
                    Cap::Round => CGLineCap::Round,
                    Cap::Square => CGLineCap::Square,
                },
            );
            CGContext::set_line_join(
                c,
                match join {
                    Join::Miter => CGLineJoin::Miter,
                    Join::Round => CGLineJoin::Round,
                    Join::Bevel => CGLineJoin::Bevel,
                },
            );
            CGContext::set_miter_limit(c, miter);
            match &layer.paint {
                Paint::Solid(colour) => {
                    let [r, g, b, a] = rgba(*colour, fg);
                    CGContext::set_rgb_stroke_color(c, r, g, b, a);
                    CGContext::stroke_path(c);
                }
                paint => {
                    CGContext::replace_path_with_stroked_path(c);
                    let bounds = CGContext::path_bounding_box(c);
                    CGContext::clip(c);
                    // The context already holds the layer's matrix, so the bounds are in the layer's units.
                    draw_gradient(ctx, paint, IDENTITY, bounds, fg);
                }
            }
        }
        Kind::Clip { .. } => {}
    }
    CGContext::restore_g_state(c);
}

/// Paints `paint` over everything the clip lets through; `matrix` takes the layer's units to the context's, and
/// `bounds` is what the clip covers in the context's units.
fn draw_gradient(ctx: &CGContext, paint: &Paint, matrix: [f64; 6], bounds: CGRect, fg: Rgb) {
    let c = Some(ctx);
    let (gradient, degenerate) = match paint {
        Paint::Linear { points, gradient } => (gradient, points[0] == points[1]),
        Paint::Radial { focal, outer, gradient } => (gradient, focal == outer),
        Paint::Solid(_) => return,
    };
    if degenerate {
        // A gradient without extent paints its last stop, as SVG does.
        let colour = gradient.stops.last().map_or(Color::Rgba([0; 4]), |(_, colour)| *colour);
        let [r, g, b, a] = rgba(colour, fg);
        CGContext::set_rgb_fill_color(c, r, g, b, a);
        CGContext::fill_rect(c, bounds);
        return;
    }
    let inner = multiply(matrix, gradient.matrix);
    CGContext::concat_ctm(c, affine(inner));
    let periods = match paint {
        Paint::Linear { points, .. } => linear_periods(points, invert(inner).map(|i| transform_rect(i, bounds))),
        _ => (-MOST_PERIODS / 4.0, MOST_PERIODS / 4.0),
    };
    let (from, to) = if gradient.spread == Spread::Pad {
        (0.0, 1.0)
    } else {
        periods
    };
    let Some(shading) = shading(gradient, (from, to), fg) else {
        return;
    };
    let options = CGGradientDrawingOptions::DrawsBeforeStartLocation | CGGradientDrawingOptions::DrawsAfterEndLocation;
    let at = |a: [f64; 2], b: [f64; 2], t: f64| CGPoint::new(a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]));
    match paint {
        Paint::Linear { points: [p0, p1], .. } => {
            CGContext::draw_linear_gradient(c, Some(&shading), at(*p0, *p1, from), at(*p0, *p1, to), options);
        }
        Paint::Radial { focal, outer, .. } => {
            let radius = |t: f64| (focal[2] + t * (outer[2] - focal[2])).max(0.0);
            let (f, o) = ([focal[0], focal[1]], [outer[0], outer[1]]);
            CGContext::draw_radial_gradient(
                c,
                Some(&shading),
                at(f, o, from),
                radius(from),
                at(f, o, to),
                radius(to),
                options,
            );
        }
        Paint::Solid(_) => {}
    }
}

/// The whole periods of a linear gradient from `p0` to `p1` that the rectangle `area` in gradient space reaches.
fn linear_periods(points: &[[f64; 2]; 2], area: Option<[[f64; 2]; 4]>) -> (f64, f64) {
    let [p0, p1] = *points;
    let d = [p1[0] - p0[0], p1[1] - p0[1]];
    let length = d[0] * d[0] + d[1] * d[1];
    let Some(corners) = area.filter(|_| length > 0.0) else {
        return (-MOST_PERIODS / 2.0, MOST_PERIODS / 2.0);
    };
    let along = corners.map(|q| ((q[0] - p0[0]) * d[0] + (q[1] - p0[1]) * d[1]) / length);
    let low = along.iter().copied().fold(f64::INFINITY, f64::min).floor();
    let high = along.iter().copied().fold(f64::NEG_INFINITY, f64::max).ceil();
    let low = low.max(-MOST_PERIODS / 2.0);
    (low, high.min(low + MOST_PERIODS).max(low + 1.0))
}

/// A Core Graphics gradient of `gradient`'s stops laid out over the periods `from` to `to`, mirrored in every other
/// period where it reflects.
fn shading(
    gradient: &Gradient,
    (from, to): (f64, f64),
    fg: Rgb,
) -> Option<objc2_core_foundation::CFRetained<CGGradient>> {
    let span = (to - from).max(1.0);
    let mut components = Vec::new();
    let mut locations = Vec::new();
    #[expect(clippy::cast_possible_truncation, reason = "at most MOST_PERIODS periods")]
    for period in (from as i64)..(to as i64).max(from as i64 + 1) {
        let reflected = gradient.spread == Spread::Reflect && period.rem_euclid(2) == 1;
        let stops: Vec<(f32, Color)> = if reflected {
            gradient
                .stops
                .iter()
                .rev()
                .map(|&(o, colour)| (1.0 - o, colour))
                .collect()
        } else {
            gradient.stops.clone()
        };
        for (offset, colour) in stops {
            #[expect(clippy::cast_precision_loss, reason = "a small period number")]
            locations.push((period as f64 - from + f64::from(offset)) / span);
            components.extend(rgba(colour, fg));
        }
    }
    // SAFETY: Core Graphics exports its colour space names when it loads and never changes them.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    // SAFETY: `components` holds four values for each of the `locations`.
    unsafe { CGGradient::with_color_components(Some(&space), components.as_ptr(), locations.as_ptr(), locations.len()) }
}

/// Adds `ops` through `matrix` to the context's path.
fn add_path(ctx: &CGContext, ops: &[Op], matrix: [f64; 6]) {
    let c = Some(ctx);
    let p = |point: [f32; 2]| {
        let [x, y] = apply(matrix, point);
        (x, y)
    };
    CGContext::begin_path(c);
    for op in ops {
        match *op {
            Op::Move(a) => {
                let (x, y) = p(a);
                CGContext::move_to_point(c, x, y);
            }
            Op::Line(a) => {
                let (x, y) = p(a);
                CGContext::add_line_to_point(c, x, y);
            }
            Op::Quad(control, a) => {
                let ((cx, cy), (x, y)) = (p(control), p(a));
                CGContext::add_quad_curve_to_point(c, cx, cy, x, y);
            }
            Op::Cubic(c1, c2, a) => {
                let ((x1, y1), (x2, y2), (x, y)) = (p(c1), p(c2), p(a));
                CGContext::add_curve_to_point(c, x1, y1, x2, y2, x, y);
            }
            Op::Close => CGContext::close_path(c),
        }
    }
}

/// `colour` as red, green, blue and alpha from 0 to 1, the foreground being `fg`.
fn rgba(colour: Color, fg: Rgb) -> [f64; 4] {
    let unit = |v: u8| f64::from(v) / 255.0;
    match colour {
        Color::Foreground(alpha) => [unit(fg.r), unit(fg.g), unit(fg.b), f64::from(alpha)],
        Color::Rgba([r, g, b, a]) => [unit(r), unit(g), unit(b), unit(a)],
    }
}

const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn affine([a, b, c, d, tx, ty]: [f64; 6]) -> CGAffineTransform {
    CGAffineTransform { a, b, c, d, tx, ty }
}

fn apply([a, b, c, d, e, f]: [f64; 6], [x, y]: [f32; 2]) -> [f64; 2] {
    let (x, y) = (f64::from(x), f64::from(y));
    [a * x + c * y + e, b * x + d * y + f]
}

/// `outer` after `inner`.
fn multiply(outer: [f64; 6], inner: [f64; 6]) -> [f64; 6] {
    let [a, b, c, d, e, f] = outer;
    let [g, h, i, j, k, l] = inner;
    [
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * l + e,
        b * k + d * l + f,
    ]
}

fn invert([a, b, c, d, e, f]: [f64; 6]) -> Option<[f64; 6]> {
    let det = a * d - b * c;
    if det.abs() < f64::EPSILON {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some([ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)])
}

/// The corners of `area` through `matrix`.
fn transform_rect(matrix: [f64; 6], area: CGRect) -> [[f64; 2]; 4] {
    let (x0, y0) = (area.origin.x, area.origin.y);
    let (x1, y1) = (x0 + area.size.width, y0 + area.size.height);
    #[expect(clippy::cast_possible_truncation, reason = "points of a cell, far within f32")]
    let corner = |x: f64, y: f64| apply(matrix, [x as f32, y as f32]);
    [corner(x0, y0), corner(x1, y0), corner(x0, y1), corner(x1, y1)]
}

/// A picture of `glyph` for the atlas: `width` × `height` pixels at `scale`, its baseline `baseline` points below the
/// top, in `fg` where it is coloured and as coverage otherwise.
pub(crate) fn pixels(
    glyph: &Glyph,
    (width, height): (usize, usize),
    scale: f64,
    baseline: f64,
    fg: Rgb,
) -> Option<Vec<u8>> {
    let span = CGRect::new(
        CGPoint::ZERO,
        objc2_core_foundation::CGSize::new(width as f64 / scale, height as f64 / scale),
    );
    crate::sprites::bitmap(width, height, scale, (0.0, 0.0), &|ctx| {
        draw(ctx, glyph, span, baseline, fg)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_viewbox_is_contained_and_centred_and_a_font_extent_sits_on_the_baseline() {
        let span = CGRect::new(CGPoint::new(10.0, 0.0), objc2_core_foundation::CGSize::new(8.0, 16.0));
        let view = Frame::View {
            view: [0.0, 0.0, 24.0, 24.0],
            size: Size::Contain,
            align: (Align::Center, Align::Center),
        };
        let m = placement(&view, span, 12.0);
        assert_eq!(apply(m, [0.0, 0.0]), [10.0, 4.0], "8 wide, centred top to bottom");
        assert_eq!(apply(m, [24.0, 24.0]), [18.0, 12.0]);
        let font = Frame::Font {
            upm: 1000.0,
            extent: [0.0, -200.0, 500.0, 1000.0],
            declared: true,
            size: Size::Advance,
            align: (Align::Start, Align::Baseline),
            pad: [0.0; 4],
        };
        let m = placement(&font, span, 12.0);
        assert_eq!(apply(m, [0.0, 0.0]), [10.0, 12.0], "the origin on the baseline");
        assert_eq!(
            apply(m, [500.0, 1000.0]),
            [18.0, -4.0],
            "the advance fills the width, y up"
        );
    }

    #[test]
    fn a_reflecting_gradient_covers_the_periods_its_area_reaches() {
        assert_eq!(
            linear_periods(
                &[[0.0, 0.0], [10.0, 0.0]],
                Some([[-5.0, 0.0], [25.0, 0.0], [-5.0, 9.0], [25.0, 9.0]])
            ),
            (-1.0, 3.0)
        );
        assert_eq!(
            invert(multiply([2.0, 0.0, 0.0, 2.0, 1.0, 1.0], IDENTITY)).map(|m| apply(m, [3.0, 5.0])),
            Some([1.0, 2.0])
        );
    }
}
