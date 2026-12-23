//! Sixel, as DEC's VT340 and xterm draw it (E27, F24): six pixels a character from a palette of colour registers the
//! image sets itself, with repeats, raster attributes and the VT340's sixteen colours to begin with. A pixel format,
//! not a file format, so it is read here rather than in the decoder service (E27); an image takes at most
//! `MOST_SIDE` pixels a side, however few bytes ask for more.

use super::Pixels;

/// The longest side of a sixel image; the rest is cut.
const MOST_SIDE: usize = 4096;
/// The colour registers an image may set, as xterm offers.
pub(crate) const REGISTERS: usize = 1024;

/// The VT340's colours, in percent of red, green and blue.
const VT340: [[u8; 3]; 16] = [
    [0, 0, 0],
    [20, 20, 80],
    [80, 13, 13],
    [20, 80, 20],
    [80, 20, 80],
    [20, 80, 80],
    [80, 80, 20],
    [53, 53, 53],
    [26, 26, 26],
    [33, 33, 60],
    [60, 26, 26],
    [33, 60, 33],
    [60, 33, 60],
    [33, 60, 60],
    [60, 60, 33],
    [80, 80, 80],
];

/// The pixels of the sixel `data` after the `q`; pixels it leaves unset are transparent, or `background` unless
/// `transparent`. None where it sets no pixel and gives no size.
pub(crate) fn decode(data: &[u8], transparent: bool, background: [u8; 3]) -> Option<Pixels> {
    let mut extent = (0usize, 0usize);
    let raster = run(data, |x, y, bits, repeat, _| {
        if bits != 0 {
            let lowest = usize::try_from(u8::BITS - bits.leading_zeros()).unwrap_or(6);
            extent.1 = extent.1.max(y + lowest);
        }
        extent.0 = extent.0.max(x + repeat);
    });
    let width = extent.0.max(raster.0).min(MOST_SIDE);
    let height = extent.1.max(raster.1).min(MOST_SIDE);
    if width == 0 || height == 0 {
        return None;
    }
    let unset = if transparent {
        [0, 0, 0, 0]
    } else {
        [background[0], background[1], background[2], 255]
    };
    let mut rgba: Vec<[u8; 4]> = vec![unset; width * height];
    run(data, |x, y, bits, repeat, colour| {
        for bit in 0..6 {
            let row = y + bit;
            if bits & (1 << bit) == 0 || row >= height {
                continue;
            }
            let start = row * width + x.min(width);
            let end = row * width + (x + repeat).min(width);
            rgba[start..end].fill(colour);
        }
    });
    Pixels::new(
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
        rgba.into_flattened(),
    )
}

/// Reads `data`, handing each sixel to `put` with its column, the row of its top pixel, its six bits (top pixel
/// lowest), how many columns it repeats for and its colour; gives the size the raster attributes ask for.
fn run(data: &[u8], mut put: impl FnMut(usize, usize, u8, usize, [u8; 4])) -> (usize, usize) {
    let mut palette: Vec<[u8; 4]> = (0..REGISTERS)
        .map(|index| VT340.get(index % 16).map_or([0, 0, 0, 255], |&rgb| percent(rgb)))
        .collect();
    let mut colour = 0;
    let (mut x, mut y) = (0usize, 0usize);
    let mut raster = (0, 0);
    let mut at = 0;
    while at < data.len() {
        let byte = data[at];
        at += 1;
        match byte {
            b'"' => {
                let values = numbers(data, &mut at);
                raster = (values.get(2).copied().unwrap_or(0), values.get(3).copied().unwrap_or(0));
            }
            b'#' => {
                let values = numbers(data, &mut at);
                let Some(&register) = values.first().filter(|&&register| register < REGISTERS) else {
                    continue;
                };
                if let [_, space, a, b, c, ..] = values[..] {
                    let clamp = |v: usize| u8::try_from(v.min(100)).unwrap_or(100);
                    match space {
                        1 => palette[register] = hls(a.min(360), clamp(b), clamp(c)),
                        2 => palette[register] = percent([clamp(a), clamp(b), clamp(c)]),
                        _ => {}
                    }
                }
                colour = register;
            }
            b'!' => {
                let repeat = numbers(data, &mut at).first().copied().unwrap_or(1).clamp(1, MOST_SIDE);
                if let Some(&sixel @ 0x3f..=0x7e) = data.get(at) {
                    at += 1;
                    if x < MOST_SIDE && y < MOST_SIDE {
                        put(x, y, sixel - 0x3f, repeat.min(MOST_SIDE - x), palette[colour]);
                    }
                    x = x.saturating_add(repeat);
                }
            }
            b'$' => x = 0,
            b'-' => {
                x = 0;
                y = y.saturating_add(6);
            }
            0x3f..=0x7e => {
                if x < MOST_SIDE && y < MOST_SIDE {
                    put(x, y, byte - 0x3f, 1, palette[colour]);
                }
                x = x.saturating_add(1);
            }
            _ => {}
        }
    }
    raster
}

/// The numbers from `at` on, separated by semicolons, each at most `MOST_SIDE * 16`; `at` moves past them.
fn numbers(data: &[u8], at: &mut usize) -> Vec<usize> {
    let mut values = vec![0usize];
    while let Some(&byte) = data.get(*at) {
        match byte {
            b'0'..=b'9' => {
                if let Some(last) = values.last_mut() {
                    *last = (*last * 10 + usize::from(byte - b'0')).min(MOST_SIDE * 16);
                }
            }
            b';' if values.len() < 8 => values.push(0),
            b';' => {}
            _ => break,
        }
        *at += 1;
    }
    values
}

/// An opaque colour from red, green and blue in percent.
fn percent(rgb: [u8; 3]) -> [u8; 4] {
    let scale = |v: u8| u8::try_from((u16::from(v) * 255 + 50) / 100).unwrap_or(u8::MAX);
    [scale(rgb[0]), scale(rgb[1]), scale(rgb[2]), 255]
}

/// An opaque colour from DEC's hue (blue at 0, red at 120, green at 240), lightness and saturation in percent.
fn hls(hue: usize, lightness: u8, saturation: u8) -> [u8; 4] {
    let hue = f64::from(u32::try_from((hue + 240) % 360).unwrap_or(0)) / 360.0;
    let (l, s) = (f64::from(lightness) / 100.0, f64::from(saturation) / 100.0);
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=255"
        )]
        let v = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        v
    };
    [channel(hue + 1.0 / 3.0), channel(hue), channel(hue - 1.0 / 3.0), 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixels_set_six_pixels_down_from_the_top_with_repeats_and_new_lines() {
        // Register 1 red, two columns of the top two pixels, then on the next band one full column in register 2.
        let image = decode(b"\"1;1;3;8#1;2;100;0;0!2B-#2;2;0;0;100~", true, [9, 9, 9]).unwrap();
        assert_eq!(
            (image.width, image.height),
            (3, 12),
            "the raster's width, the bands' height"
        );
        let at = |x: usize, y: usize| image.rgba[(y * 3 + x) * 4..][..4].to_vec();
        assert_eq!(at(0, 0), [255, 0, 0, 255]);
        assert_eq!(at(1, 1), [255, 0, 0, 255]);
        assert_eq!(at(0, 2), [0, 0, 0, 0], "B sets only the top two pixels");
        assert_eq!(at(2, 0), [0, 0, 0, 0], "the raster is wider than the data");
        assert_eq!(at(0, 6), [0, 0, 255, 255]);
        assert_eq!(at(0, 11), [0, 0, 255, 255]);
    }

    #[test]
    fn an_opaque_image_fills_the_rest_with_the_background_and_hls_puts_red_at_120() {
        let image = decode(b"#3;1;120;50;100@?", false, [1, 2, 3]).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba, [255, 0, 0, 255, 1, 2, 3, 255]);
    }

    #[test]
    fn huge_repeats_and_sizes_stop_at_the_most_side() {
        let image = decode(b"\"1;1;99999;99999!99999~", true, [0; 3]).unwrap();
        assert_eq!((image.width, image.height), (4096, 4096));
        assert!(decode(b"#5", true, [0; 3]).is_none(), "no pixels and no size");
    }
}
