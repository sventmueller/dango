use std::sync::Arc;

use super::*;
use ide_terminal::glyph::Foreground;

const SIDE: usize = 10;
const FG: Rgb = Rgb { r: 0, g: 255, b: 0 };
const RED: Color = Color::Rgba([255, 0, 0, 255]);
const BLUE: Color = Color::Rgba([0, 0, 255, 255]);
const BLACK: Color = Color::Rgba([0, 0, 0, 255]);
const WHITE: Color = Color::Rgba([255, 255, 255, 255]);

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

fn span(width: f64, height: f64) -> CGRect {
    CGRect::new(CGPoint::ZERO, objc2_core_foundation::CGSize::new(width, height))
}

/// A viewBox as large as the picture, so a glyph's units are its pixels, y down.
fn pixel_frame() -> Frame {
    Frame::View {
        view: [0.0, 0.0, 10.0, 10.0],
        size: Size::Stretch,
        align: (Align::Start, Align::Start),
    }
}

fn rectangle(x0: f32, y0: f32, x1: f32, y1: f32) -> Arc<[Op]> {
    Arc::from(vec![
        Op::Move([x0, y0]),
        Op::Line([x1, y0]),
        Op::Line([x1, y1]),
        Op::Line([x0, y1]),
        Op::Close,
    ])
}

fn layer(kind: Kind, path: Arc<[Op]>, paint: Paint) -> Layer {
    Layer {
        kind,
        path,
        matrix: IDENTITY,
        paint,
    }
}

fn fill(path: Arc<[Op]>, paint: Paint) -> Layer {
    layer(Kind::Fill { even_odd: false }, path, paint)
}

fn whole(paint: Paint) -> Layer {
    fill(rectangle(0.0, 0.0, 10.0, 10.0), paint)
}

fn stroke(cap: Cap, join: Join, path: Arc<[Op]>, width: f64, paint: Paint) -> Layer {
    layer(
        Kind::Stroke {
            width,
            cap,
            join,
            miter: 4.0,
        },
        path,
        paint,
    )
}

fn gradient(stops: Vec<(f32, Color)>, spread: Spread) -> Gradient {
    Gradient {
        stops,
        spread,
        matrix: IDENTITY,
    }
}

fn dark_to_light(spread: Spread) -> Gradient {
    gradient(vec![(0.0, BLACK), (1.0, WHITE)], spread)
}

/// The glyph's pixels as red, green, blue and alpha, row by row from the top.
fn render(layers: Vec<Layer>) -> Vec<[u8; 4]> {
    let glyph = Glyph {
        id: 1,
        width: 1,
        frame: pixel_frame(),
        layers,
        foreground: Foreground::Mixed,
    };
    let bgra = pixels(&glyph, (SIDE, SIDE), 1.0, 8.0, FG).unwrap();
    bgra.as_chunks::<4>()
        .0
        .iter()
        .map(|&[b, g, r, a]| [r, g, b, a])
        .collect()
}

fn at(picture: &[[u8; 4]], x: usize, y: usize) -> [u8; 4] {
    picture[y * SIDE + x]
}

fn reddish(p: [u8; 4]) -> bool {
    p[0] > 200 && p[1] < 60 && p[2] < 60 && p[3] == 255
}

fn bluish(p: [u8; 4]) -> bool {
    p[2] > 200 && p[0] < 60 && p[1] < 60 && p[3] == 255
}

fn greenish(p: [u8; 4]) -> bool {
    p[1] > 200 && p[0] < 60 && p[2] < 60 && p[3] == 255
}

fn empty(p: [u8; 4]) -> bool {
    p[3] == 0
}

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

fn font(extent: [f64; 4], upm: f64, declared: bool, size: Size, align: (Align, Align), pad: [f64; 4]) -> Frame {
    Frame::Font {
        upm,
        extent,
        declared,
        size,
        align,
        pad,
    }
}

#[test]
fn a_font_extent_fills_the_height_from_the_bottom_or_the_width_around_the_middle() {
    let cells = span(10.0, 20.0);
    let extent = [0.0, -200.0, 1000.0, 1000.0];
    let start = (Align::Start, Align::Start);
    let m = placement(&font(extent, 1000.0, true, Size::Height, start, [0.0; 4]), cells, 0.0);
    assert!(
        close(apply(m, [0.0, -200.0]), [0.0, 20.0]),
        "the extent's bottom on the span's"
    );
    assert!(close(apply(m, [0.0, 800.0]), [0.0, 0.0]), "its top on the span's top");
    let middle = (Align::Start, Align::Center);
    let m = placement(&font(extent, 1000.0, true, Size::Advance, middle, [0.0; 4]), cells, 0.0);
    assert!(
        close(apply(m, [1000.0, 300.0]), [10.0, 10.0]),
        "the extent's middle at the span's"
    );
}

#[test]
fn a_covering_font_extent_aligns_to_the_far_edges_and_a_stretched_one_fills_both_ways() {
    let cells = span(10.0, 20.0);
    let extent = [0.0, -200.0, 1000.0, 1000.0];
    let end = (Align::End, Align::End);
    let m = placement(&font(extent, 1000.0, true, Size::Cover, end, [0.0; 4]), cells, 0.0);
    assert!(
        close(apply(m, [1000.0, 800.0]), [10.0, 0.0]),
        "right edge and top meet the span's"
    );
    assert!(close(apply(m, [0.0, 800.0]), [-10.0, 0.0]), "twice as wide as the span");
    let start = (Align::Start, Align::Start);
    let m = placement(&font(extent, 1000.0, true, Size::Stretch, start, [0.0; 4]), cells, 0.0);
    assert!(close(apply(m, [0.0, -200.0]), [0.0, 20.0]));
    assert!(
        close(apply(m, [1000.0, 800.0]), [10.0, 0.0]),
        "the extent fills the span"
    );
}

#[test]
fn an_undeclared_extent_is_contained_no_larger_than_the_em_and_padding_shrinks_the_room() {
    let cells = span(10.0, 20.0);
    let extent = [0.0, 0.0, 1000.0, 1000.0];
    let start = (Align::Start, Align::Start);
    let declared = placement(&font(extent, 2000.0, true, Size::Contain, start, [0.0; 4]), cells, 0.0);
    assert!((declared[0] - 0.01).abs() < 1e-12, "fits the width");
    let undeclared = placement(&font(extent, 2000.0, false, Size::Contain, start, [0.0; 4]), cells, 0.0);
    assert!(
        (undeclared[0] - 0.005).abs() < 1e-12,
        "the em caps it: 10 points for 2000 units"
    );
    let padded = placement(
        &font(extent, 1000.0, true, Size::Stretch, start, [0.25, 0.0, 0.0, 0.5]),
        cells,
        0.0,
    );
    assert!(
        close(apply(padded, [0.0, 0.0]), [5.0, 20.0]),
        "left padding moves the origin"
    );
    assert!(
        close(apply(padded, [1000.0, 1000.0]), [10.0, 5.0]),
        "top padding lowers the top"
    );
}

#[test]
fn a_viewbox_covers_or_stretches_and_aligns_to_its_end() {
    let cells = span(10.0, 10.0);
    let cover = Frame::View {
        view: [0.0, 0.0, 10.0, 20.0],
        size: Size::Cover,
        align: (Align::End, Align::End),
    };
    let m = placement(&cover, cells, 0.0);
    assert!(
        close(apply(m, [10.0, 20.0]), [10.0, 10.0]),
        "the far corner meets the span's"
    );
    assert!(close(apply(m, [0.0, 0.0]), [0.0, -10.0]), "overhangs above");
    let stretch = Frame::View {
        view: [2.0, 2.0, 10.0, 20.0],
        size: Size::Stretch,
        align: (Align::Start, Align::Start),
    };
    let m = placement(&stretch, cells, 0.0);
    assert!(close(apply(m, [2.0, 2.0]), [0.0, 0.0]));
    assert!(close(apply(m, [12.0, 22.0]), [10.0, 10.0]));
}

#[test]
fn matrices_without_an_inverse_and_gradients_without_extent_have_fallbacks() {
    assert_eq!(invert([0.0, 0.0, 0.0, 0.0, 3.0, 4.0]), None);
    assert_eq!(invert([1.0, 2.0, 2.0, 4.0, 0.0, 0.0]), None, "parallel axes");
    let most = (-MOST_PERIODS / 2.0, MOST_PERIODS / 2.0);
    assert_eq!(linear_periods(&[[0.0, 0.0], [10.0, 0.0]], None), most);
    let corners = Some([[0.0, 0.0], [5.0, 0.0], [0.0, 5.0], [5.0, 5.0]]);
    assert_eq!(linear_periods(&[[1.0, 1.0], [1.0, 1.0]], corners), most, "no length");
    let far = Some([[-1e6, 0.0], [1e6, 0.0], [-1e6, 1.0], [1e6, 1.0]]);
    assert_eq!(
        linear_periods(&[[0.0, 0.0], [1.0, 0.0]], far),
        (-MOST_PERIODS / 2.0, MOST_PERIODS / 2.0),
        "capped at the most periods"
    );
    let inside = Some([[2.0, 0.0], [3.0, 0.0], [2.0, 1.0], [3.0, 1.0]]);
    assert_eq!(
        linear_periods(&[[0.0, 0.0], [10.0, 0.0]], inside),
        (0.0, 1.0),
        "at least one"
    );
}

#[test]
fn colours_are_fixed_or_the_foreground_with_an_alpha() {
    assert_eq!(rgba(Color::Rgba([255, 0, 51, 255]), FG), [1.0, 0.0, 0.2, 1.0]);
    assert_eq!(rgba(Color::Foreground(0.5), FG), [0.0, 1.0, 0.0, 0.5]);
    let corners = transform_rect([2.0, 0.0, 0.0, 3.0, 1.0, 1.0], span(1.0, 1.0));
    assert_eq!(corners, [[1.0, 1.0], [3.0, 1.0], [1.0, 4.0], [3.0, 4.0]]);
}

#[test]
fn a_solid_fill_paints_its_path_in_a_fixed_colour_or_the_foreground() {
    let picture = render(vec![
        fill(rectangle(0.0, 0.0, 5.0, 10.0), Paint::Solid(RED)),
        fill(rectangle(5.0, 0.0, 10.0, 5.0), Paint::Solid(Color::Foreground(1.0))),
    ]);
    assert!(reddish(at(&picture, 2, 7)), "{:?}", at(&picture, 2, 7));
    assert!(greenish(at(&picture, 7, 2)), "{:?}", at(&picture, 7, 2));
    assert!(empty(at(&picture, 7, 7)));
}

#[test]
fn an_even_odd_fill_leaves_the_inner_ring_open() {
    let ring: Arc<[Op]> = rectangle(0.0, 0.0, 10.0, 10.0)
        .iter()
        .chain(rectangle(3.0, 3.0, 7.0, 7.0).iter())
        .copied()
        .collect();
    let picture = render(vec![layer(
        Kind::Fill { even_odd: true },
        ring.clone(),
        Paint::Solid(RED),
    )]);
    assert!(reddish(at(&picture, 1, 1)));
    assert!(empty(at(&picture, 5, 5)), "the hole");
    let solid = render(vec![layer(Kind::Fill { even_odd: false }, ring, Paint::Solid(RED))]);
    assert!(
        reddish(at(&solid, 5, 5)),
        "nonzero fills the same-direction inner square"
    );
}

#[test]
fn curves_close_a_path_like_lines() {
    let path: Arc<[Op]> = Arc::from(vec![
        Op::Move([0.0, 0.0]),
        Op::Quad([5.0, 0.0], [10.0, 0.0]),
        Op::Cubic([10.0, 3.0], [10.0, 7.0], [10.0, 10.0]),
        Op::Line([0.0, 10.0]),
        Op::Close,
    ]);
    let picture = render(vec![fill(path, Paint::Solid(BLUE))]);
    assert!(bluish(at(&picture, 5, 5)));
    assert!(bluish(at(&picture, 9, 0)), "the straight curves keep the corners");
}

#[test]
fn a_layer_matrix_scales_its_path() {
    let mut big = fill(rectangle(0.0, 0.0, 2.0, 2.0), Paint::Solid(RED));
    big.matrix = [2.0, 0.0, 0.0, 2.0, 0.0, 0.0];
    let picture = render(vec![big]);
    assert!(reddish(at(&picture, 3, 3)));
    assert!(empty(at(&picture, 6, 6)));
}

#[test]
fn a_clip_limits_only_the_layers_it_counts() {
    let clip = |layers, even_odd| {
        layer(
            Kind::Clip { layers, even_odd },
            rectangle(0.0, 0.0, 5.0, 10.0),
            Paint::Solid(RED),
        )
    };
    let picture = render(vec![
        clip(1, false),
        whole(Paint::Solid(RED)),
        fill(rectangle(0.0, 8.0, 10.0, 10.0), Paint::Solid(BLUE)),
    ]);
    assert!(reddish(at(&picture, 2, 2)));
    assert!(empty(at(&picture, 7, 2)), "clipped away");
    assert!(bluish(at(&picture, 7, 9)), "the layer after the clip's count is whole");
    let open = render(vec![clip(5, true), whole(Paint::Solid(RED))]);
    assert!(reddish(at(&open, 2, 2)));
    assert!(
        empty(at(&open, 7, 2)),
        "a clip counting past the last layer still holds"
    );
}

#[test]
fn stroke_caps_reach_past_the_ends_of_a_line() {
    let line = || -> Arc<[Op]> { Arc::from(vec![Op::Move([4.0, 5.0]), Op::Line([7.0, 5.0])]) };
    let inked = |cap| {
        let picture = render(vec![stroke(cap, Join::Miter, line(), 4.0, Paint::Solid(RED))]);
        (at(&picture, 3, 4)[3], at(&picture, 5, 4)[3], at(&picture, 5, 1)[3])
    };
    assert_eq!(inked(Cap::Butt), (0, 255, 0), "ends at the line's end");
    assert_eq!(inked(Cap::Square), (255, 255, 0), "a square end half the width beyond");
    let (round, middle, _) = inked(Cap::Round);
    assert!(round > 0 && middle == 255, "a round end beyond: {round}");
}

#[test]
fn stroke_joins_all_draw_the_corner() {
    let corner = || -> Arc<[Op]> { Arc::from(vec![Op::Move([1.0, 8.0]), Op::Line([5.0, 2.0]), Op::Line([9.0, 8.0])]) };
    for join in [Join::Miter, Join::Round, Join::Bevel] {
        let picture = render(vec![stroke(
            Cap::Butt,
            join,
            corner(),
            2.0,
            Paint::Solid(Color::Foreground(1.0)),
        )]);
        assert!(at(&picture, 5, 3)[3] > 0, "{join:?}");
        assert!(empty(at(&picture, 1, 1)), "{join:?}");
    }
}

#[test]
fn a_padded_linear_gradient_runs_from_its_first_stop_to_its_last() {
    let paint = Paint::Linear {
        points: [[0.0, 0.0], [10.0, 0.0]],
        gradient: dark_to_light(Spread::Pad),
    };
    let picture = render(vec![whole(paint)]);
    let (left, right) = (at(&picture, 0, 5), at(&picture, 9, 5));
    assert!(left[0] < 60 && right[0] > 190, "{left:?} {right:?}");
    assert_eq!((left[3], right[3]), (255, 255));
}

#[test]
fn a_reflecting_gradient_turns_back_and_a_repeating_one_starts_again() {
    let along = |spread| Paint::Linear {
        points: [[0.0, 0.0], [5.0, 0.0]],
        gradient: dark_to_light(spread),
    };
    let reflected = render(vec![whole(along(Spread::Reflect))]);
    let (light, back) = (at(&reflected, 4, 5)[0], at(&reflected, 9, 5)[0]);
    assert!(u16::from(light) > u16::from(back) + 100, "{light} then {back}");
    let repeated = render(vec![whole(along(Spread::Repeat))]);
    let (end, again) = (at(&repeated, 4, 5)[0], at(&repeated, 5, 5)[0]);
    assert!(u16::from(end) > u16::from(again) + 100, "{end} then {again}");
}

#[test]
fn a_gradient_without_extent_paints_its_last_stop() {
    let stops = vec![(0.0, BLUE), (1.0, RED)];
    let linear = Paint::Linear {
        points: [[3.0, 3.0], [3.0, 3.0]],
        gradient: gradient(stops.clone(), Spread::Pad),
    };
    assert!(reddish(at(&render(vec![whole(linear)]), 5, 5)));
    let radial = Paint::Radial {
        focal: [5.0, 5.0, 2.0],
        outer: [5.0, 5.0, 2.0],
        gradient: gradient(stops, Spread::Pad),
    };
    assert!(reddish(at(&render(vec![whole(radial)]), 1, 1)));
    let none = Paint::Linear {
        points: [[3.0, 3.0], [3.0, 3.0]],
        gradient: gradient(Vec::new(), Spread::Pad),
    };
    assert!(
        empty(at(&render(vec![whole(none)]), 5, 5)),
        "no stops paint transparent"
    );
}

#[test]
fn a_radial_gradient_grows_from_its_focus() {
    let radial = |spread| Paint::Radial {
        focal: [5.0, 5.0, 0.0],
        outer: [5.0, 5.0, 5.0],
        gradient: dark_to_light(spread),
    };
    let padded = render(vec![whole(radial(Spread::Pad))]);
    let (centre, corner) = (at(&padded, 5, 5)[0], at(&padded, 0, 0)[0]);
    assert!(
        u16::from(centre) + 100 < u16::from(corner),
        "{centre} in the middle, {corner} outside"
    );
    let reflected = render(vec![whole(radial(Spread::Reflect))]);
    assert!(reflected.iter().all(|p| p[3] == 255), "the whole square painted");
}

#[test]
fn a_stroke_painted_with_a_gradient_stays_on_its_line() {
    let line: Arc<[Op]> = Arc::from(vec![Op::Move([0.0, 5.0]), Op::Line([10.0, 5.0])]);
    let paint = Paint::Linear {
        points: [[0.0, 0.0], [10.0, 0.0]],
        gradient: dark_to_light(Spread::Pad),
    };
    let picture = render(vec![stroke(Cap::Butt, Join::Miter, line, 2.0, paint)]);
    let (left, right) = (at(&picture, 0, 4), at(&picture, 9, 4));
    assert_eq!((left[3], right[3]), (255, 255));
    assert!(left[0] < right[0], "{left:?} {right:?}");
    assert!(empty(at(&picture, 5, 1)));
}
