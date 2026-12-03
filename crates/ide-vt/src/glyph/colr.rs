//! `colrv0` and `colrv1` (§8.6, §8.7): a container of simple-glyph outlines with an OpenType `COLR` table and a
//! `CPAL` table, read with `read-fonts`, which is fuzzed, as the protocol asks. Version 0's layers become filled
//! layers; version 1's paint graph is walked, with its depth and visits bounded and cycles refused, into the same
//! layers: solid colours, linear and radial gradients and every kind of transform, composed `src-over`. Any other
//! paint, such as a sweep gradient, a variable paint or another blend mode, refuses the registration rather than
//! drawing something else (§8.7).

use std::sync::Arc;

use read_fonts::tables::colr::{Colr, CompositeMode, Extend, Paint as ColrPaint};
use read_fonts::tables::cpal::Cpal;
use read_fonts::types::GlyphId;
use read_fonts::{FontData, FontRead};

use super::glyf;
use super::{Color, Gradient, IDENTITY, Kind, Layer, Op, Paint, Refusal, Spread};

/// An outline a container carries, with the bounds of its points.
type Carried = (Arc<[Op]>, Option<[f64; 4]>);

/// The most outlines a container carries.
const MOST_GLYPHS: usize = 1024;
/// How deep a paint graph may nest.
const MOST_DEPTH: usize = 32;
/// The most layers a paint graph may make.
const MOST_LAYERS: usize = 1024;
/// The most paints a walk of a paint graph visits; a child that several paints share is walked once for each of them.
const MOST_VISITS: usize = 8 * MOST_LAYERS;
/// The most colour stops a paint graph's gradients take together, twice `vg`'s 128 layers of 16; gradients that share
/// a colour line each keep a copy of it.
const MOST_STOPS: usize = 2 * 128 * 16;
/// The palette index that stands for the foreground.
const FOREGROUND: u16 = 0xffff;

/// The layers of a `colrv0` or `colrv1` container (`v1` for the latter) and the extent its base glyph's clip box
/// or outline gives (x0, y0, x1, y1).
pub(crate) fn container(bytes: &[u8], v1: bool) -> Result<(Vec<Layer>, Option<[f64; 4]>), Refusal> {
    let mut at = 0;
    let mut take = |count: usize| -> Result<&[u8], Refusal> {
        let end = at + count;
        let taken = bytes.get(at..end).ok_or(Refusal::MalformedPayload)?;
        at = end;
        Ok(taken)
    };
    let u16_of = |b: &[u8]| usize::from(u16::from_be_bytes([b[0], b[1]]));
    let count = u16_of(take(2)?);
    if count == 0 || count > MOST_GLYPHS {
        return Err(Refusal::MalformedPayload);
    }
    let mut outlines = Vec::with_capacity(count);
    let mut spent = 0;
    for _ in 0..count {
        let length = u16_of(take(2)?);
        let record = take(length)?;
        // An empty record is a glyph without an outline, as in a font's `glyf` table.
        let (path, bounds, size) = if record.is_empty() {
            (Vec::new(), None, 0)
        } else {
            glyf::outline(record, spent)?
        };
        spent += size;
        outlines.push((Arc::<[Op]>::from(path), bounds));
    }
    let colr_length = u16_of(take(2)?);
    if colr_length == 0 {
        return Err(Refusal::MalformedPayload);
    }
    let colr = take(colr_length)?.to_vec();
    let cpal_length = u16_of(take(2)?);
    let cpal = take(cpal_length)?.to_vec();
    if at != bytes.len() {
        return Err(Refusal::MalformedPayload);
    }
    let colr = Colr::read(FontData::new(&colr)).map_err(|_| Refusal::MalformedPayload)?;
    let palette = palette(&cpal)?;
    let mut walk = Walk {
        colr: &colr,
        outlines: &outlines,
        palette: &palette,
        active: Vec::new(),
        layers: Vec::new(),
        visits: 0,
        stops: std::cell::Cell::new(0),
    };
    let base = base_glyph(&colr, v1).ok_or(Refusal::MalformedPayload)?;
    match colr.v1_base_glyph(base) {
        Ok(Some((paint, id))) if v1 => {
            walk.active.push(id);
            walk.paint(&paint, IDENTITY, 0)?;
        }
        _ => {
            let range = colr
                .v0_base_glyph(base)
                .ok()
                .flatten()
                .ok_or(Refusal::MalformedPayload)?;
            for index in range {
                let (glyph, colour) = colr.v0_layer(index).map_err(|_| Refusal::MalformedPayload)?;
                let path = walk.outline(glyph.to_u16())?;
                let colour = walk.colour(colour, 1.0)?;
                walk.push(Layer {
                    kind: Kind::Fill { even_odd: false },
                    path,
                    matrix: IDENTITY,
                    paint: Paint::Solid(colour),
                })?;
            }
        }
    }
    let clip = colr.v1_clip_box(base).ok().flatten().map(|clip| {
        let (x0, y0, x1, y1) = match clip {
            read_fonts::tables::colr::ClipBox::Format1(c) => (c.x_min(), c.y_min(), c.x_max(), c.y_max()),
            read_fonts::tables::colr::ClipBox::Format2(c) => (c.x_min(), c.y_min(), c.x_max(), c.y_max()),
        };
        [x0, y0, x1, y1].map(|v| f64::from(v.to_i16()))
    });
    let own = usize::try_from(base.to_u32())
        .ok()
        .and_then(|index| outlines.get(index))
        .and_then(|(_, bounds)| *bounds);
    let extent = clip.or(own).or_else(|| union(&outlines));
    Ok((walk.layers, extent))
}

/// The glyph the container draws: the last base glyph no other paint draws with `PaintColrGlyph`. That is glyph 0
/// where the container is built as §8.6 says; tools that cut a letter out of a font, the protocol's own examples among
/// them, number the glyphs anew, keep records for the parts the letter is built from, and may keep a coloured
/// `.notdef` as glyph 0, so the letter is the last record nothing else draws.
fn base_glyph(colr: &Colr, v1: bool) -> Option<GlyphId> {
    let zero = GlyphId::new(0);
    if v1 {
        let list = colr.base_glyph_list()?.ok();
        if let Some(list) = list {
            let records = list.base_glyph_paint_records();
            let mut drawn = std::collections::HashSet::new();
            let mut budget = 4096;
            for record in records {
                if let Ok(paint) = record.paint(list.offset_data()) {
                    referenced(colr, &paint, &mut drawn, &mut budget, 0);
                }
            }
            let root = records
                .iter()
                .map(|record| record.glyph_id())
                .rfind(|glyph| !drawn.contains(&glyph.to_u16()));
            if let Some(root) = root {
                return Some(GlyphId::from(root));
            }
        }
    }
    let records = colr.base_glyph_records()?.ok()?;
    records
        .last()
        .map(|record| GlyphId::from(record.glyph_id()))
        .or(Some(zero))
}

/// Adds the glyphs `paint` draws with `PaintColrGlyph` to `drawn`, walking at most `budget` paints in all.
fn referenced(
    colr: &Colr,
    paint: &ColrPaint,
    drawn: &mut std::collections::HashSet<u16>,
    budget: &mut usize,
    depth: usize,
) {
    if *budget == 0 || depth > MOST_DEPTH {
        return;
    }
    *budget -= 1;
    let children: Vec<ColrPaint> = match paint {
        ColrPaint::ColrGlyph(glyph) => {
            drawn.insert(glyph.glyph_id().to_u16());
            return;
        }
        ColrPaint::ColrLayers(layers) => {
            let first = usize::try_from(layers.first_layer_index()).unwrap_or(usize::MAX);
            (first..first.saturating_add(usize::from(layers.num_layers())))
                .filter_map(|index| colr.v1_layer(index).ok().map(|(inner, _)| inner))
                .collect()
        }
        ColrPaint::Glyph(glyph) => glyph.paint().ok().into_iter().collect(),
        ColrPaint::Composite(composite) => [composite.source_paint().ok(), composite.backdrop_paint().ok()]
            .into_iter()
            .flatten()
            .collect(),
        _ => transform(paint)
            .ok()
            .flatten()
            .map(|(_, child)| child)
            .into_iter()
            .collect(),
    };
    for child in &children {
        referenced(colr, child, drawn, budget, depth + 1);
    }
}

/// The bounds of all outlines.
fn union(outlines: &[Carried]) -> Option<[f64; 4]> {
    outlines
        .iter()
        .filter_map(|(_, bounds)| *bounds)
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// The colours of the first palette of a `CPAL` table, RGBA; none for an empty table.
fn palette(bytes: &[u8]) -> Result<Vec<[u8; 4]>, Refusal> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let cpal = Cpal::read(FontData::new(bytes)).map_err(|_| Refusal::MalformedPayload)?;
    let records = cpal
        .color_records_array()
        .transpose()
        .map_err(|_| Refusal::MalformedPayload)?
        .unwrap_or_default();
    let first = cpal
        .color_record_indices()
        .first()
        .map_or(0, |index| usize::from(index.get()));
    let entries = usize::from(cpal.num_palette_entries());
    let palette = records
        .get(first..first + entries)
        .ok_or(Refusal::MalformedPayload)?
        .iter()
        .map(|record| [record.red(), record.green(), record.blue(), record.alpha()])
        .collect();
    Ok(palette)
}

/// A walk of a paint graph into layers.
struct Walk<'a> {
    colr: &'a Colr<'a>,
    outlines: &'a [Carried],
    palette: &'a [[u8; 4]],
    /// The paints of `PaintColrLayers` and `PaintColrGlyph` being walked, to refuse cycles.
    active: Vec<usize>,
    layers: Vec<Layer>,
    /// The paints walked so far.
    visits: usize,
    /// The colour stops the gradients so far took.
    stops: std::cell::Cell<usize>,
}

impl Walk<'_> {
    fn outline(&self, glyph: u16) -> Result<Arc<[Op]>, Refusal> {
        self.outlines
            .get(usize::from(glyph))
            .map(|(path, _)| Arc::clone(path))
            .ok_or(Refusal::MalformedPayload)
    }

    fn colour(&self, index: u16, alpha: f32) -> Result<Color, Refusal> {
        if index == FOREGROUND {
            return Ok(Color::Foreground(alpha.clamp(0.0, 1.0)));
        }
        let [r, g, b, a] = *self.palette.get(usize::from(index)).ok_or(Refusal::MalformedPayload)?;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=255"
        )]
        let a = (f32::from(a) * alpha.clamp(0.0, 1.0)).round().clamp(0.0, 255.0) as u8;
        Ok(Color::Rgba([r, g, b, a]))
    }

    fn push(&mut self, layer: Layer) -> Result<(), Refusal> {
        if self.layers.len() >= MOST_LAYERS {
            return Err(Refusal::OutlineTooLarge);
        }
        self.layers.push(layer);
        Ok(())
    }

    /// Walks `paint` under `matrix`, from glyph units to the glyph's.
    fn paint(&mut self, paint: &ColrPaint, matrix: [f64; 6], depth: usize) -> Result<(), Refusal> {
        self.visits += 1;
        // §8.7 refuses a paint graph the terminal cannot render with `malformed_payload`, as for depth and cycles.
        if depth > MOST_DEPTH || self.visits > MOST_VISITS {
            return Err(Refusal::MalformedPayload);
        }
        let bad = |_| Refusal::MalformedPayload;
        match paint {
            ColrPaint::ColrLayers(layers) => {
                let first = usize::try_from(layers.first_layer_index()).map_err(|_| Refusal::MalformedPayload)?;
                for index in first..first + usize::from(layers.num_layers()) {
                    let (inner, id) = self.colr.v1_layer(index).map_err(bad)?;
                    self.enter(id)?;
                    self.paint(&inner, matrix, depth + 1)?;
                    self.active.pop();
                }
                Ok(())
            }
            ColrPaint::ColrGlyph(glyph) => {
                let (inner, id) = self
                    .colr
                    .v1_base_glyph(GlyphId::new(u32::from(glyph.glyph_id().to_u16())))
                    .map_err(bad)?
                    .ok_or(Refusal::MalformedPayload)?;
                self.enter(id)?;
                self.paint(&inner, matrix, depth + 1)?;
                self.active.pop();
                Ok(())
            }
            ColrPaint::Glyph(glyph) => {
                let path = self.outline(glyph.glyph_id().to_u16())?;
                let child = glyph.paint().map_err(bad)?;
                if let Some(fill) = self.fill(&child, IDENTITY, depth + 1)? {
                    return self.push(Layer {
                        kind: Kind::Fill { even_odd: false },
                        path,
                        matrix,
                        paint: fill,
                    });
                }
                // A glyph that clips a group of layers: one level of clipping, as `vg` has.
                let outer = std::mem::take(&mut self.layers);
                self.paint(&child, matrix, depth + 1)?;
                let inner = std::mem::replace(&mut self.layers, outer);
                if inner.iter().any(|layer| matches!(layer.kind, Kind::Clip { .. })) || inner.len() > 127 {
                    return Err(Refusal::MalformedPayload);
                }
                if inner.is_empty() {
                    return Ok(());
                }
                self.push(Layer {
                    kind: Kind::Clip {
                        layers: u8::try_from(inner.len()).map_err(|_| Refusal::MalformedPayload)?,
                        even_odd: false,
                    },
                    path,
                    matrix,
                    paint: Paint::Solid(Color::Foreground(1.0)),
                })?;
                for layer in inner {
                    self.push(layer)?;
                }
                Ok(())
            }
            ColrPaint::Composite(composite) => {
                if composite.composite_mode() != CompositeMode::SrcOver {
                    return Err(Refusal::MalformedPayload);
                }
                self.paint(&composite.backdrop_paint().map_err(bad)?, matrix, depth + 1)?;
                self.paint(&composite.source_paint().map_err(bad)?, matrix, depth + 1)
            }
            ColrPaint::Solid(_) | ColrPaint::LinearGradient(_) | ColrPaint::RadialGradient(_) => {
                // A paint outside any glyph covers everything the span shows.
                let fill = self.fill(paint, IDENTITY, depth)?.ok_or(Refusal::MalformedPayload)?;
                let cover = [-32768.0, 32767.0];
                let path: Arc<[Op]> = Arc::from(vec![
                    Op::Move([cover[0], cover[0]]),
                    Op::Line([cover[1], cover[0]]),
                    Op::Line([cover[1], cover[1]]),
                    Op::Line([cover[0], cover[1]]),
                    Op::Close,
                ]);
                self.push(Layer {
                    kind: Kind::Fill { even_odd: false },
                    path,
                    matrix,
                    paint: fill,
                })
            }
            _ => match transform(paint)? {
                Some((step, child)) => self.paint(&child, multiply(matrix, step), depth + 1),
                None => Err(Refusal::MalformedPayload),
            },
        }
    }

    /// The paint that fills a glyph with `paint`, its transforms gathered into the gradient's matrix (`matrix`);
    /// none where it is no single fill but a group of layers.
    fn fill(&self, paint: &ColrPaint, matrix: [f64; 6], depth: usize) -> Result<Option<Paint>, Refusal> {
        if depth > MOST_DEPTH {
            return Err(Refusal::MalformedPayload);
        }
        let bad = |_| Refusal::MalformedPayload;
        let point =
            |x: read_fonts::types::FWord, y: read_fonts::types::FWord| [f64::from(x.to_i16()), f64::from(y.to_i16())];
        Ok(Some(match paint {
            ColrPaint::Solid(solid) => Paint::Solid(self.colour(solid.palette_index(), solid.alpha().to_f32())?),
            ColrPaint::LinearGradient(linear) => {
                let line = linear.color_line().map_err(bad)?;
                let (p0, p1, p2) = (
                    point(linear.x0(), linear.y0()),
                    point(linear.x1(), linear.y1()),
                    point(linear.x2(), linear.y2()),
                );
                Paint::Linear {
                    points: [p0, rotated_end(p0, p1, p2)],
                    gradient: self.gradient(line.extend(), line.color_stops(), matrix)?,
                }
            }
            ColrPaint::RadialGradient(radial) => {
                let line = radial.color_line().map_err(bad)?;
                let (c0, c1) = (point(radial.x0(), radial.y0()), point(radial.x1(), radial.y1()));
                Paint::Radial {
                    focal: [c0[0], c0[1], f64::from(radial.radius0().to_u16())],
                    outer: [c1[0], c1[1], f64::from(radial.radius1().to_u16())],
                    gradient: self.gradient(line.extend(), line.color_stops(), matrix)?,
                }
            }
            _ => match transform(paint)? {
                Some((step, child)) => return self.fill(&child, multiply(matrix, step), depth + 1),
                None => return Ok(None),
            },
        }))
    }

    fn gradient(
        &self,
        extend: Extend,
        stops: &[read_fonts::tables::colr::ColorStop],
        matrix: [f64; 6],
    ) -> Result<Gradient, Refusal> {
        let spread = match extend {
            Extend::Pad => Spread::Pad,
            Extend::Repeat => Spread::Repeat,
            Extend::Reflect => Spread::Reflect,
            _ => return Err(Refusal::MalformedPayload),
        };
        let taken = self.stops.get() + stops.len();
        if taken > MOST_STOPS {
            return Err(Refusal::OutlineTooLarge);
        }
        self.stops.set(taken);
        let mut stops = stops
            .iter()
            .map(|stop| {
                Ok((
                    stop.stop_offset().to_f32(),
                    self.colour(stop.palette_index(), stop.alpha().to_f32())?,
                ))
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        if stops.is_empty() {
            return Err(Refusal::MalformedPayload);
        }
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        if stops.len() == 1 {
            stops.push(stops[0]);
        }
        Ok(Gradient { stops, spread, matrix })
    }

    fn enter(&mut self, id: usize) -> Result<(), Refusal> {
        if self.active.contains(&id) {
            return Err(Refusal::MalformedPayload);
        }
        self.active.push(id);
        Ok(())
    }
}

/// The matrix a transform paint applies and the paint under it; none for a paint that is no transform. A variable
/// transform is refused.
fn transform<'a>(paint: &ColrPaint<'a>) -> Result<Option<([f64; 6], ColrPaint<'a>)>, Refusal> {
    let bad = |_| Refusal::MalformedPayload;
    let around = |m: [f64; 6], x: read_fonts::types::FWord, y: read_fonts::types::FWord| {
        let (cx, cy) = (f64::from(x.to_i16()), f64::from(y.to_i16()));
        multiply(
            multiply([1.0, 0.0, 0.0, 1.0, cx, cy], m),
            [1.0, 0.0, 0.0, 1.0, -cx, -cy],
        )
    };
    let degrees = |v: read_fonts::types::F2Dot14| f64::from(v.to_f32()) * std::f64::consts::PI;
    let rotate = |a: f64| [a.cos(), a.sin(), -a.sin(), a.cos(), 0.0, 0.0];
    let skew = |x: f64, y: f64| [1.0, y.tan(), -x.tan(), 1.0, 0.0, 0.0];
    let scale = |x: f32, y: f32| [f64::from(x), 0.0, 0.0, f64::from(y), 0.0, 0.0];
    Ok(Some(match paint {
        ColrPaint::Transform(t) => {
            let a = t.transform().map_err(bad)?;
            let m = [a.xx(), a.yx(), a.xy(), a.yy(), a.dx(), a.dy()].map(|v| v.to_f64());
            (m, t.paint().map_err(bad)?)
        }
        ColrPaint::Translate(t) => (
            [
                1.0,
                0.0,
                0.0,
                1.0,
                f64::from(t.dx().to_i16()),
                f64::from(t.dy().to_i16()),
            ],
            t.paint().map_err(bad)?,
        ),
        ColrPaint::Scale(t) => (
            scale(t.scale_x().to_f32(), t.scale_y().to_f32()),
            t.paint().map_err(bad)?,
        ),
        ColrPaint::ScaleAroundCenter(t) => (
            around(
                scale(t.scale_x().to_f32(), t.scale_y().to_f32()),
                t.center_x(),
                t.center_y(),
            ),
            t.paint().map_err(bad)?,
        ),
        ColrPaint::ScaleUniform(t) => (scale(t.scale().to_f32(), t.scale().to_f32()), t.paint().map_err(bad)?),
        ColrPaint::ScaleUniformAroundCenter(t) => (
            around(
                scale(t.scale().to_f32(), t.scale().to_f32()),
                t.center_x(),
                t.center_y(),
            ),
            t.paint().map_err(bad)?,
        ),
        ColrPaint::Rotate(t) => (rotate(degrees(t.angle())), t.paint().map_err(bad)?),
        ColrPaint::RotateAroundCenter(t) => (
            around(rotate(degrees(t.angle())), t.center_x(), t.center_y()),
            t.paint().map_err(bad)?,
        ),
        ColrPaint::Skew(t) => (
            skew(degrees(t.x_skew_angle()), degrees(t.y_skew_angle())),
            t.paint().map_err(bad)?,
        ),
        ColrPaint::SkewAroundCenter(t) => (
            around(
                skew(degrees(t.x_skew_angle()), degrees(t.y_skew_angle())),
                t.center_x(),
                t.center_y(),
            ),
            t.paint().map_err(bad)?,
        ),
        _ => return Ok(None),
    }))
}

/// `outer` after `inner`: a point goes through `inner` first.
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

/// The end of COLR v1's linear gradient as a two-point one: `p1` moved along the line through `p0` at right
/// angles to `p0`–`p2`, which only turns the gradient's colour lines.
fn rotated_end(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2]) -> [f64; 2] {
    let normal = [p2[1] - p0[1], p0[0] - p2[0]];
    let length = normal[0] * normal[0] + normal[1] * normal[1];
    if length == 0.0 {
        return p1;
    }
    let along = ((p1[0] - p0[0]) * normal[0] + (p1[1] - p0[1]) * normal[1]) / length;
    [p0[0] + along * normal[0], p0[1] + along * normal[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A COLR v0 table: base glyph 0 with layers glyph 1 in palette entry 0 and glyph 1 again in the foreground.
    fn colr_v0() -> Vec<u8> {
        let mut t = vec![0, 0, 0, 1];
        t.extend(14u32.to_be_bytes());
        t.extend(20u32.to_be_bytes());
        t.extend([0, 2]);
        t.extend([0, 0, 0, 0, 0, 2]);
        t.extend([0, 1, 0, 0, 0, 1, 0xff, 0xff]);
        t
    }

    /// A CPAL table of one palette with one colour, opaque green.
    fn cpal() -> Vec<u8> {
        let mut t = vec![0, 0, 0, 1, 0, 1, 0, 1];
        t.extend(14u32.to_be_bytes());
        t.extend([0, 0]);
        t.extend([0, 255, 0, 255]);
        t
    }

    fn container_of(colr: &[u8], cpal: &[u8]) -> Vec<u8> {
        let square = super::super::glyf::tests::square();
        let mut c = vec![0, 2];
        c.extend([0, 0]);
        c.extend(u16::try_from(square.len()).unwrap().to_be_bytes());
        c.extend(&square);
        c.extend(u16::try_from(colr.len()).unwrap().to_be_bytes());
        c.extend(colr);
        c.extend(u16::try_from(cpal.len()).unwrap().to_be_bytes());
        c.extend(cpal);
        c
    }

    #[test]
    fn version_0_layers_fill_their_outlines_with_palette_colours_and_the_foreground() {
        let (layers, extent) = container(&container_of(&colr_v0(), &cpal()), false).unwrap();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].paint, Paint::Solid(Color::Rgba([0, 255, 0, 255])));
        assert_eq!(layers[1].paint, Paint::Solid(Color::Foreground(1.0)));
        assert_eq!(layers[0].path.len(), 6);
        assert_eq!(
            extent,
            Some([0.0, 0.0, 100.0, 100.0]),
            "glyph 0 is empty, so the outlines' bounds"
        );
    }

    #[test]
    fn of_two_base_glyphs_the_last_is_drawn_as_cut_out_letters_need() {
        // Base glyph 0 with no layers, as a `.notdef` kept by a subsetter, then glyph 1 with the square in green.
        let mut colr = vec![0, 0, 0, 2];
        colr.extend(14u32.to_be_bytes());
        colr.extend(26u32.to_be_bytes());
        colr.extend([0, 1]);
        colr.extend([0, 0, 0, 0, 0, 0]);
        colr.extend([0, 1, 0, 0, 0, 1]);
        colr.extend([0, 1, 0, 0]);
        let (layers, _) = container(&container_of(&colr, &cpal()), false).unwrap();
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].paint, Paint::Solid(Color::Rgba([0, 255, 0, 255])));
    }

    #[test]
    fn broken_containers_and_missing_palettes_are_malformed() {
        let good = container_of(&colr_v0(), &cpal());
        assert_eq!(
            container(&good[..good.len() - 1], false).unwrap_err(),
            Refusal::MalformedPayload
        );
        assert_eq!(
            container(&container_of(&colr_v0(), &[]), false).unwrap_err(),
            Refusal::MalformedPayload
        );
        assert_eq!(container(&[0, 0], false).unwrap_err(), Refusal::MalformedPayload);
    }

    /// A COLR v1 table whose base glyph 0 is a `PaintColrLayers` of `width` layers that all paint one child of the
    /// same kind, nested `depth` deep down to an empty one: a few hundred bytes whose walk visits `width` to the
    /// power of `depth` paints, none of which makes a layer.
    fn colr_v1_shared(width: u8, depth: u32) -> Vec<u8> {
        let mut t = vec![0, 1, 0, 0];
        t.extend([0; 10]);
        t.extend(34u32.to_be_bytes());
        t.extend(50u32.to_be_bytes());
        t.extend([0; 12]);
        // The base glyph list: glyph 0's paint right after its record.
        t.extend(1u32.to_be_bytes());
        t.extend([0, 0]);
        t.extend(10u32.to_be_bytes());
        t.extend([1, width, 0, 0, 0, 0]);
        // The layer list: `width` entries per level, each the offset of the next level's paint.
        let layers = u32::from(width) * depth;
        let paints = 4 + 4 * layers;
        t.extend(layers.to_be_bytes());
        for index in 0..layers {
            t.extend((paints + 6 * (index / u32::from(width))).to_be_bytes());
        }
        for level in 1..=depth {
            let (count, first) = if level < depth {
                (width, level * u32::from(width))
            } else {
                (0, 0)
            };
            t.extend([1, count]);
            t.extend(first.to_be_bytes());
        }
        t
    }

    #[test]
    fn a_paint_graph_whose_shared_children_multiply_the_walk_is_refused() {
        let container = |colr: &[u8]| {
            let mut c = vec![0, 1, 0, 0];
            c.extend(u16::try_from(colr.len()).unwrap().to_be_bytes());
            c.extend(colr);
            c.extend([0, 0]);
            c
        };
        let (layers, _) = super::container(&container(&colr_v1_shared(4, 6)), true).unwrap();
        assert!(layers.is_empty(), "5461 visits are within the budget");
        assert_eq!(
            super::container(&container(&colr_v1_shared(2, 20)), true).unwrap_err(),
            Refusal::MalformedPayload,
            "two million visits are not"
        );
    }

    #[test]
    fn the_end_of_a_skewed_linear_gradient_turns_onto_the_normal() {
        assert_eq!(rotated_end([0.0, 0.0], [10.0, 10.0], [0.0, 10.0]), [10.0, 0.0]);
        assert_eq!(
            multiply([1.0, 0.0, 0.0, 1.0, 5.0, 0.0], [2.0, 0.0, 0.0, 2.0, 0.0, 0.0])[..],
            [2.0, 0.0, 0.0, 2.0, 5.0, 0.0]
        );
    }
}
