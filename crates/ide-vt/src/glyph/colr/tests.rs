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

/// A field of a paint table: bytes in place, or a subtable reached by an `Offset24` from the paint's start.
enum Part {
    Bytes(Vec<u8>),
    Sub(Vec<u8>),
}

fn words(values: &[i16]) -> Part {
    Part::Bytes(values.iter().flat_map(|v| v.to_be_bytes()).collect())
}

/// A paint table of `format` whose subtables follow it.
fn node(format: u8, parts: Vec<Part>) -> Vec<u8> {
    let fixed = 1 + parts
        .iter()
        .map(|part| match part {
            Part::Bytes(bytes) => bytes.len(),
            Part::Sub(_) => 3,
        })
        .sum::<usize>();
    let mut out = vec![format];
    let mut tail = Vec::new();
    for part in parts {
        match part {
            Part::Bytes(bytes) => out.extend(bytes),
            Part::Sub(sub) => {
                out.extend(&u32::try_from(fixed + tail.len()).unwrap().to_be_bytes()[1..]);
                tail.extend(sub);
            }
        }
    }
    out.extend(tail);
    out
}

const ONE: i16 = 0x4000;
const HALF: i16 = 0x2000;
const FOREGROUND_INDEX: u16 = 0xffff;

fn solid(index: u16, alpha: i16) -> Vec<u8> {
    node(2, vec![Part::Bytes(index.to_be_bytes().to_vec()), words(&[alpha])])
}

fn glyph(paint: Vec<u8>, id: u16) -> Vec<u8> {
    node(10, vec![Part::Sub(paint), Part::Bytes(id.to_be_bytes().to_vec())])
}

fn colr_glyph(id: u16) -> Vec<u8> {
    node(11, vec![Part::Bytes(id.to_be_bytes().to_vec())])
}

fn layers(count: u8, first: u32) -> Vec<u8> {
    node(
        1,
        vec![Part::Bytes(vec![count]), Part::Bytes(first.to_be_bytes().to_vec())],
    )
}

/// A transform paint of `format` over `child` with its 16-bit `fields`.
fn wrap(format: u8, child: Vec<u8>, fields: &[i16]) -> Vec<u8> {
    node(format, vec![Part::Sub(child), words(fields)])
}

fn composite(source: Vec<u8>, mode: u8, backdrop: Vec<u8>) -> Vec<u8> {
    node(
        32,
        vec![Part::Sub(source), Part::Bytes(vec![mode]), Part::Sub(backdrop)],
    )
}

/// A colour line: its extend mode and stops of offset, palette index and alpha.
fn line(extend: u8, stops: &[(i16, u16, i16)]) -> Vec<u8> {
    let mut t = vec![extend];
    t.extend(u16::try_from(stops.len()).unwrap().to_be_bytes());
    for &(offset, index, alpha) in stops {
        t.extend(offset.to_be_bytes());
        t.extend(index.to_be_bytes());
        t.extend(alpha.to_be_bytes());
    }
    t
}

fn linear(line: Vec<u8>, points: [i16; 6]) -> Vec<u8> {
    node(4, vec![Part::Sub(line), words(&points)])
}

/// A radial gradient from the circle x0, y0, r0 to x1, y1, r1.
fn radial(line: Vec<u8>, circles: [i16; 6]) -> Vec<u8> {
    node(6, vec![Part::Sub(line), words(&circles)])
}

fn list(paints: &[Vec<u8>], record: impl Fn(usize, u32) -> Vec<u8>) -> Vec<u8> {
    let mut t = u32::try_from(paints.len()).unwrap().to_be_bytes().to_vec();
    let size = record(0, 0).len();
    let mut at = 4 + size * paints.len();
    for (index, paint) in paints.iter().enumerate() {
        t.extend(record(index, u32::try_from(at).unwrap()));
        at += paint.len();
    }
    for paint in paints {
        t.extend(paint);
    }
    t
}

/// A COLR v1 table of base glyphs in ascending order, a layer list and a clip box for glyph 0.
fn colr_v1(base: &[(u16, Vec<u8>)], layer_list: &[Vec<u8>], clip: Option<[i16; 4]>) -> Vec<u8> {
    let paints: Vec<Vec<u8>> = base.iter().map(|(_, paint)| paint.clone()).collect();
    let base_list = list(&paints, |index, offset| {
        let mut record = base.get(index).map_or(0, |(id, _)| *id).to_be_bytes().to_vec();
        record.extend(offset.to_be_bytes());
        record
    });
    let layer_bytes = if layer_list.is_empty() {
        Vec::new()
    } else {
        list(layer_list, |_, offset| offset.to_be_bytes().to_vec())
    };
    let clip_bytes = clip.map(|bounds| {
        let mut t = vec![1];
        t.extend(1u32.to_be_bytes());
        t.extend([0, 0, 0, 0, 0, 0, 12]);
        t.push(1);
        t.extend(bounds.iter().flat_map(|v| v.to_be_bytes()));
        t
    });
    let layer_at = if layer_bytes.is_empty() {
        0
    } else {
        34 + base_list.len()
    };
    let clip_at = clip_bytes
        .as_ref()
        .map_or(0, |_| 34 + base_list.len() + layer_bytes.len());
    let mut t = vec![0, 1, 0, 0];
    t.extend([0; 10]);
    t.extend(34u32.to_be_bytes());
    t.extend(u32::try_from(layer_at).unwrap().to_be_bytes());
    t.extend(u32::try_from(clip_at).unwrap().to_be_bytes());
    t.extend([0; 8]);
    t.extend(base_list);
    t.extend(layer_bytes);
    t.extend(clip_bytes.unwrap_or_default());
    t
}

type Walked = Result<(Vec<Layer>, Option<[f64; 4]>), Refusal>;

fn v1_of(base: &[(u16, Vec<u8>)], layer_list: &[Vec<u8>]) -> Walked {
    container(&container_of(&colr_v1(base, layer_list, None), &cpal()), true)
}

fn v1(paint: Vec<u8>) -> Walked {
    v1_of(&[(0, paint)], &[])
}

fn green(alpha: u8) -> Color {
    Color::Rgba([0, 255, 0, alpha])
}

fn close(a: [f64; 6], b: [f64; 6]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
}

#[test]
fn a_solid_glyph_takes_its_palette_colour_with_the_paints_alpha() {
    let (layers, extent) = v1(glyph(solid(0, HALF), 1)).unwrap();
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].kind, Kind::Fill { even_odd: false });
    assert_eq!(layers[0].path.len(), 6);
    assert_eq!(layers[0].matrix, IDENTITY);
    assert_eq!(layers[0].paint, Paint::Solid(green(128)));
    assert_eq!(extent, Some([0.0, 0.0, 100.0, 100.0]));
    let (layers, _) = v1(glyph(solid(0, 0x7fff), 1)).unwrap();
    assert_eq!(layers[0].paint, Paint::Solid(green(255)), "alpha is capped at one");
    let (layers, _) = v1(glyph(solid(FOREGROUND_INDEX, HALF), 1)).unwrap();
    assert_eq!(layers[0].paint, Paint::Solid(Color::Foreground(0.5)));
    assert_eq!(v1(glyph(solid(3, ONE), 1)).unwrap_err(), Refusal::MalformedPayload);
    assert_eq!(v1(glyph(solid(0, ONE), 9)).unwrap_err(), Refusal::MalformedPayload);
}

#[test]
fn a_paint_outside_any_glyph_covers_the_whole_span() {
    let (layers, _) = v1(solid(0, ONE)).unwrap();
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].path.len(), 5);
    assert_eq!(layers[0].path[0], Op::Move([-32768.0, -32768.0]));
    assert_eq!(layers[0].path[2], Op::Line([32767.0, 32767.0]));
    assert_eq!(layers[0].paint, Paint::Solid(green(255)));
}

#[test]
fn a_linear_gradient_sorts_its_stops_and_keeps_its_points() {
    let stops = line(0, &[(ONE, FOREGROUND_INDEX, ONE), (0, 0, ONE)]);
    let (layers, _) = v1(glyph(linear(stops, [0, 0, 100, 0, 0, 100]), 1)).unwrap();
    assert_eq!(
        layers[0].paint,
        Paint::Linear {
            points: [[0.0, 0.0], [100.0, 0.0]],
            gradient: Gradient {
                stops: vec![(0.0, green(255)), (1.0, Color::Foreground(1.0))],
                spread: Spread::Pad,
                matrix: IDENTITY,
            },
        }
    );
    let reflect = line(2, &[(0, 0, ONE), (ONE, 0, ONE)]);
    let (layers, _) = v1(glyph(linear(reflect, [0, 0, 100, 0, 0, 100]), 1)).unwrap();
    let Paint::Linear { gradient, .. } = &layers[0].paint else {
        panic!("{:?}", layers[0].paint);
    };
    assert_eq!(gradient.spread, Spread::Reflect);
}

#[test]
fn a_radial_gradient_of_one_stop_repeats_it_at_both_ends() {
    let stops = line(1, &[(HALF, 0, ONE)]);
    let (layers, _) = v1(glyph(radial(stops, [10, 20, 0, 30, 40, 50]), 1)).unwrap();
    assert_eq!(
        layers[0].paint,
        Paint::Radial {
            focal: [10.0, 20.0, 0.0],
            outer: [30.0, 40.0, 50.0],
            gradient: Gradient {
                stops: vec![(0.5, green(255)), (0.5, green(255))],
                spread: Spread::Repeat,
                matrix: IDENTITY,
            },
        }
    );
}

#[test]
fn gradients_without_stops_or_with_an_unknown_extend_are_malformed() {
    let empty = line(0, &[]);
    assert_eq!(
        v1(glyph(linear(empty, [0, 0, 100, 0, 0, 100]), 1)).unwrap_err(),
        Refusal::MalformedPayload
    );
    let unknown = line(3, &[(0, 0, ONE)]);
    assert_eq!(
        v1(glyph(radial(unknown, [0, 0, 0, 0, 0, 10]), 1)).unwrap_err(),
        Refusal::MalformedPayload
    );
    let missing = line(0, &[(0, 7, ONE)]);
    assert_eq!(
        v1(glyph(linear(missing, [0, 0, 100, 0, 0, 100]), 1)).unwrap_err(),
        Refusal::MalformedPayload,
        "a stop outside the palette"
    );
}

#[test]
fn a_transform_inside_a_glyph_goes_into_the_gradients_matrix() {
    let stops = line(0, &[(0, 0, ONE), (ONE, 0, ONE)]);
    let scaled = wrap(20, linear(stops, [0, 0, 100, 0, 0, 100]), &[HALF]);
    let (layers, _) = v1(glyph(scaled, 1)).unwrap();
    assert_eq!(layers[0].matrix, IDENTITY);
    let Paint::Linear { gradient, .. } = &layers[0].paint else {
        panic!("{:?}", layers[0].paint);
    };
    assert_eq!(gradient.matrix, [0.5, 0.0, 0.0, 0.5, 0.0, 0.0]);
    let (layers, _) = v1(glyph(wrap(14, solid(0, ONE), &[5, 5]), 1)).unwrap();
    assert_eq!(layers[0].paint, Paint::Solid(green(255)));
}

#[test]
fn every_kind_of_transform_moves_the_glyph_it_wraps() {
    let cases: [(u8, &[i16], [f64; 6]); 9] = [
        (14, &[10, -5], [1.0, 0.0, 0.0, 1.0, 10.0, -5.0]),
        (16, &[HALF, 0x6000], [0.5, 0.0, 0.0, 1.5, 0.0, 0.0]),
        (18, &[HALF, HALF, 100, 0], [0.5, 0.0, 0.0, 0.5, 50.0, 0.0]),
        (20, &[HALF], [0.5, 0.0, 0.0, 0.5, 0.0, 0.0]),
        (22, &[HALF, 0, 100], [0.5, 0.0, 0.0, 0.5, 0.0, 50.0]),
        (24, &[HALF], [0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
        (26, &[ONE, 50, 50], [-1.0, 0.0, 0.0, -1.0, 100.0, 100.0]),
        (28, &[0x1000, 0], [1.0, 0.0, -1.0, 1.0, 0.0, 0.0]),
        (30, &[0, 0x1000, 10, 0], [1.0, 1.0, 0.0, 1.0, 0.0, -10.0]),
    ];
    for (format, fields, expected) in cases {
        let (layers, _) = v1(wrap(format, glyph(solid(0, ONE), 1), fields)).unwrap();
        assert!(
            close(layers[0].matrix, expected),
            "format {format}: {:?}",
            layers[0].matrix
        );
    }
    let affine: Vec<u8> = [2, 0, 0, 1, 3, 4]
        .iter()
        .flat_map(|v: &i32| (v << 16).to_be_bytes())
        .collect();
    let transformed = node(12, vec![Part::Sub(glyph(solid(0, ONE), 1)), Part::Sub(affine)]);
    let (layers, _) = v1(transformed).unwrap();
    assert_eq!(layers[0].matrix, [2.0, 0.0, 0.0, 1.0, 3.0, 4.0]);
    let nested = wrap(14, wrap(20, glyph(solid(0, ONE), 1), &[HALF]), &[10, -5]);
    let (layers, _) = v1(nested).unwrap();
    assert_eq!(layers[0].matrix, [0.5, 0.0, 0.0, 0.5, 10.0, -5.0]);
}

#[test]
fn a_glyph_drawn_by_another_is_not_the_base_and_paints_where_it_is_drawn() {
    let base = composite(colr_glyph(1), 3, glyph(solid(FOREGROUND_INDEX, ONE), 1));
    let (layers, extent) = v1_of(&[(0, base), (1, glyph(solid(0, ONE), 1))], &[]).unwrap();
    assert_eq!(layers.len(), 2, "the backdrop, then the source");
    assert_eq!(layers[0].paint, Paint::Solid(Color::Foreground(1.0)));
    assert_eq!(layers[1].paint, Paint::Solid(green(255)));
    assert_eq!(extent, Some([0.0, 0.0, 100.0, 100.0]));
}

#[test]
fn a_paint_graph_that_draws_itself_again_is_refused() {
    let refused = v1_of(&[(0, layers(1, 0)), (1, colr_glyph(1))], &[colr_glyph(1)]);
    assert_eq!(refused.unwrap_err(), Refusal::MalformedPayload);
    assert_eq!(
        v1(colr_glyph(4)).unwrap_err(),
        Refusal::MalformedPayload,
        "a glyph without a paint"
    );
}

#[test]
fn a_glyph_over_a_group_of_layers_clips_them_once() {
    let (walked, _) = v1_of(
        &[(0, glyph(layers(2, 0), 1))],
        &[solid(0, ONE), solid(FOREGROUND_INDEX, ONE)],
    )
    .unwrap();
    assert_eq!(walked.len(), 3);
    assert_eq!(
        walked[0].kind,
        Kind::Clip {
            layers: 2,
            even_odd: false
        }
    );
    assert_eq!(walked[0].path.len(), 6);
    assert_eq!(walked[1].paint, Paint::Solid(green(255)));
    assert_eq!(walked[2].paint, Paint::Solid(Color::Foreground(1.0)));
    let (empty, _) = v1(glyph(layers(0, 0), 1)).unwrap();
    assert!(empty.is_empty());
    let nested = v1_of(&[(0, glyph(glyph(layers(1, 0), 1), 1))], &[solid(0, ONE)]);
    assert_eq!(nested.unwrap_err(), Refusal::MalformedPayload, "one level of clipping");
    assert_eq!(
        v1(layers(1, 0)).unwrap_err(),
        Refusal::MalformedPayload,
        "a layer the list lacks"
    );
}

#[test]
fn only_source_over_composites_and_no_variable_or_sweep_paint_is_drawn() {
    let src = composite(glyph(solid(0, ONE), 1), 1, glyph(solid(0, ONE), 1));
    assert_eq!(v1(src).unwrap_err(), Refusal::MalformedPayload);
    let sweep = node(8, vec![Part::Sub(line(0, &[(0, 0, ONE)])), words(&[0, 0, 0, ONE])]);
    assert_eq!(v1(glyph(sweep, 1)).unwrap_err(), Refusal::MalformedPayload);
    let variable = node(
        15,
        vec![
            Part::Sub(glyph(solid(0, ONE), 1)),
            words(&[1, 1]),
            Part::Bytes(vec![0; 4]),
        ],
    );
    assert_eq!(v1(variable).unwrap_err(), Refusal::MalformedPayload);
    let var_solid = node(3, vec![words(&[0, ONE]), Part::Bytes(vec![0; 4])]);
    assert_eq!(v1(var_solid).unwrap_err(), Refusal::MalformedPayload);
}

#[test]
fn a_paint_graph_too_deep_or_of_too_many_layers_is_refused() {
    let mut deep = glyph(solid(0, ONE), 1);
    for _ in 0..40 {
        deep = wrap(14, deep, &[1, 1]);
    }
    assert_eq!(v1(deep).unwrap_err(), Refusal::MalformedPayload);
    let mut list: Vec<Vec<u8>> = (0..5).map(|_| layers(255, 5)).collect();
    list.extend((0..255).map(|_| solid(0, ONE)));
    assert_eq!(
        v1_of(&[(0, layers(5, 0))], &list).unwrap_err(),
        Refusal::OutlineTooLarge,
        "1275 layers"
    );
}

#[test]
fn the_clip_box_of_the_base_glyph_is_its_extent() {
    let colr = colr_v1(&[(0, glyph(solid(0, ONE), 1))], &[], Some([-10, -20, 110, 120]));
    let (_, extent) = container(&container_of(&colr, &cpal()), true).unwrap();
    assert_eq!(extent, Some([-10.0, -20.0, 110.0, 120.0]));
    assert_eq!(
        container(&container_of(&colr, &cpal()), false).unwrap_err(),
        Refusal::MalformedPayload,
        "as colrv0 it has no base glyph records"
    );
}
