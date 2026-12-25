//! A colour with opacity, how it lies over a ground, and WCAG's contrast.

/// A colour in sRGB with straight alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// Steps of the search for the smallest shift that reaches a contrast; 16 halvings are finer than a byte.
const HALVINGS: u32 = 16;

impl Rgba {
    pub const BLACK: Rgba = Rgba::hex(0x000000);
    pub const WHITE: Rgba = Rgba::hex(0xFFFFFF);

    /// The opaque colour `0xRRGGBB`.
    pub const fn hex(rgb: u32) -> Rgba {
        let [_, r, g, b] = rgb.to_be_bytes();
        Rgba { r, g, b, a: u8::MAX }
    }

    /// The colour written as `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
    pub fn parse(text: &str) -> Option<Rgba> {
        let digits = text.trim().strip_prefix('#')?;
        let nibbles = digits
            .chars()
            .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
            .collect::<Option<Vec<u8>>>()?;
        let bytes: Vec<u8> = match nibbles.len() {
            3 | 4 => nibbles.iter().map(|n| n * 17).collect(),
            6 | 8 => nibbles.chunks(2).map(|pair| pair[0] * 16 + pair[1]).collect(),
            _ => return None,
        };
        Some(Rgba {
            r: bytes[0],
            g: bytes[1],
            b: bytes[2],
            a: bytes.get(3).copied().unwrap_or(u8::MAX),
        })
    }

    /// The same colour with the share `opacity` of its own.
    #[must_use]
    pub fn faded(self, opacity: f64) -> Rgba {
        Rgba {
            a: byte(f64::from(self.a) * opacity.clamp(0.0, 1.0)),
            ..self
        }
    }

    /// The opaque colour seen where this one lies over the opaque `ground`.
    #[must_use]
    pub fn over(self, ground: Rgba) -> Rgba {
        Rgba {
            a: u8::MAX,
            ..ground.mix(self, f64::from(self.a) / 255.0)
        }
    }

    /// This colour moved the share `amount` of the way to `other`, its opacity kept.
    #[must_use]
    pub fn mix(self, other: Rgba, amount: f64) -> Rgba {
        let channel = |from: u8, to: u8| byte(f64::from(from) + (f64::from(to) - f64::from(from)) * amount);
        Rgba {
            r: channel(self.r, other.r),
            g: channel(self.g, other.g),
            b: channel(self.b, other.b),
            a: self.a,
        }
    }

    /// The relative luminance WCAG defines, of the colour without its opacity.
    pub fn luminance(self) -> f64 {
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }

    /// WCAG's contrast ratio of this colour as it shows over the opaque `ground`, from 1 to 21.
    pub fn contrast(self, ground: Rgba) -> f64 {
        let (x, y) = (self.over(ground).luminance() + 0.05, ground.luminance() + 0.05);
        x.max(y) / x.min(y)
    }

    /// This colour, opaque and moved towards black or white just far enough to keep `minimum` contrast on every one of
    /// `grounds`; as it is when it does already. Where no colour can, the one that comes closest.
    #[must_use]
    pub fn readable(self, grounds: &[Rgba], minimum: f64) -> Rgba {
        let least = |colour: Rgba| {
            grounds
                .iter()
                .map(|g| colour.contrast(*g))
                .fold(f64::INFINITY, f64::min)
        };
        if least(self) >= minimum {
            return self;
        }
        let Some(first) = grounds.first() else { return self };
        let solid = self.over(*first);
        let toward = if least(Rgba::BLACK) > least(Rgba::WHITE) {
            Rgba::BLACK
        } else {
            Rgba::WHITE
        };
        if least(toward) < minimum {
            return toward;
        }
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..HALVINGS {
            let middle = f64::midpoint(low, high);
            if least(solid.mix(toward, middle)) >= minimum {
                high = middle;
            } else {
                low = middle;
            }
        }
        solid.mix(toward, high)
    }
}

fn byte(value: f64) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte"
    )]
    let byte = value.round().clamp(0.0, 255.0) as u8;
    byte
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_of_writing_a_colour_is_read() {
        let mocha = Rgba::hex(0x1E1E2E);
        assert_eq!(Rgba::parse("#1e1e2e"), Some(mocha));
        assert_eq!(Rgba::parse(" #1E1E2EFF "), Some(mocha));
        assert_eq!(Rgba::parse("#1e1e2e80"), Some(Rgba { a: 0x80, ..mocha }));
        assert_eq!(Rgba::parse("#fa0"), Some(Rgba::hex(0xFFAA00)));
        assert_eq!(Rgba::parse("#fa08").map(|c| c.a), Some(0x88));
        for wrong in ["", "#", "#12", "#12345", "1e1e2e", "#1e1e2g", "#ääää", "rgb(1,2,3)"] {
            assert_eq!(Rgba::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_see_through_colour_shows_its_ground() {
        assert_eq!(Rgba::WHITE.faded(0.0).over(Rgba::BLACK), Rgba::BLACK);
        assert_eq!(Rgba::WHITE.over(Rgba::BLACK), Rgba::WHITE);
        assert_eq!(Rgba::WHITE.faded(0.5).over(Rgba::BLACK).r, 128);
        assert!((Rgba::WHITE.contrast(Rgba::BLACK) - 21.0).abs() < 0.01);
    }

    #[test]
    fn text_is_moved_only_as_far_as_it_must() {
        let grey = Rgba::hex(0x7C7F93);
        let paper = Rgba::hex(0xEFF1F5);
        assert!(grey.contrast(paper) < 4.5);
        let moved = grey.readable(&[paper], 4.5);
        assert!((4.5..4.7).contains(&moved.contrast(paper)), "{}", moved.contrast(paper));
        assert_eq!(moved.readable(&[paper], 4.5), moved);
    }

    #[test]
    fn between_black_and_white_the_closest_colour_is_taken() {
        let both = [Rgba::BLACK, Rgba::WHITE];
        let best = Rgba::hex(0x888888).readable(&both, 4.5);
        assert!(best == Rgba::BLACK || best == Rgba::WHITE);
        assert_eq!(Rgba::WHITE.readable(&[], 4.5), Rgba::WHITE);
    }
}
