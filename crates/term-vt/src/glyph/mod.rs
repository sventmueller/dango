//! The Glyph Protocol (E27, F221; the text this follows is Raphael Amorim's v1.18,
//! <https://rapha.land/introducing-glyph-protocol-for-terminals/>):
//! glyphs a program registers for the codepoints U+100000 to U+1003FF of its session, sent as `vg` path data, a
//! `glyf` outline or a `COLR` v0 or v1 colour glyph, and kept here parsed and checked against the protocol's limits
//! as layers of paths and paints the renderer draws into the character's cells.

mod colr;
mod glyf;
mod vg;

use std::sync::Arc;

pub use crate::term::Glossary;
pub(crate) use colr::container;
pub(crate) use glyf::outline;
pub(crate) use vg::layers;

/// The first codepoint of the registration block.
pub const FIRST: u32 = 0x10_0000;
/// The last codepoint of the registration block.
pub const LAST: u32 = 0x10_03ff;

/// Whether `c` is in the registration block.
pub fn registrable(c: char) -> bool {
    (FIRST..=LAST).contains(&u32::from(c))
}

/// A registered glyph.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    /// The terminal's own number for it, unique for the terminal's life, for caches of its pictures.
    pub id: u64,
    /// The cells its span is wide where nothing else sizes the character: 1 or 2.
    pub width: u8,
    /// How its coordinates map onto the span.
    pub frame: Frame,
    /// Its layers, painted in order.
    pub layers: Vec<Layer>,
    /// How it uses the foreground colour.
    pub foreground: Foreground,
}

/// Which colours a glyph paints with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foreground {
    /// Only the foreground at full strength: it is drawn like text, as a coverage mask tinted at draw time.
    Only,
    /// The foreground among fixed colours, or with an alpha of its own.
    Mixed,
    /// Fixed colours only.
    None,
}

/// How a glyph's coordinates map onto its span (§8.5, §8.9.3).
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Frame {
    /// A font outline in units per em, y up from the baseline.
    Font {
        upm: f64,
        /// The extent x, y, width and height (`0`, `ymin`, `aw`, `lh`), declared or the outline's bounds.
        extent: [f64; 4],
        /// Whether the program declared the extent, which caps `contain` by the em when it did not.
        declared: bool,
        size: Size,
        align: (Align, Align),
        /// Insets top, right, bottom, left as fractions of the span.
        pad: [f64; 4],
    },
    /// A viewBox, y down.
    View {
        view: [f64; 4],
        size: Size,
        align: (Align, Align),
    },
}

/// A size mode (§8.5.3).
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Height,
    Advance,
    Contain,
    Cover,
    Stretch,
}

/// Where an extent sits on one axis (§8.5.4): `Start` is the left and, for a font outline, the bottom; for a
/// viewBox the top.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Baseline,
}

/// One step of a path.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Move([f32; 2]),
    Line([f32; 2]),
    Quad([f32; 2], [f32; 2]),
    Cubic([f32; 2], [f32; 2], [f32; 2]),
    Close,
}

/// A path drawn one way, with one paint.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub kind: Kind,
    pub path: Arc<[Op]>,
    /// The affine matrix `a b c d e f` from the layer's coordinates to the glyph's.
    pub matrix: [f64; 6],
    pub paint: Paint,
}

/// What a layer does with its path.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Fill {
        even_odd: bool,
    },
    Stroke {
        width: f64,
        cap: Cap,
        join: Join,
        miter: f64,
    },
    /// Clips the next `layers` layers to the path.
    Clip {
        layers: u8,
        even_odd: bool,
    },
}

/// A stroke's ends.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Butt,
    Round,
    Square,
}

/// A stroke's corners.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

/// A colour: the cell's foreground with an alpha, or a fixed sRGB colour with straight alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Color {
    /// The cell's foreground with this alpha.
    Foreground(f32),
    /// A fixed colour, red, green, blue and alpha.
    Rgba([u8; 4]),
}

/// What a layer is painted with.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// From the first point to the second.
    Linear {
        points: [[f64; 2]; 2],
        gradient: Gradient,
    },
    /// From the focal circle to the outer one, each x, y and radius.
    Radial {
        focal: [f64; 3],
        outer: [f64; 3],
        gradient: Gradient,
    },
}

/// The stops of a gradient and how it continues past them.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub stops: Vec<(f32, Color)>,
    pub spread: Spread,
    /// The affine matrix from gradient space to the layer's coordinates.
    pub matrix: [f64; 6],
}

/// How a gradient goes on past its ends.
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spread {
    Pad,
    Reflect,
    Repeat,
}

/// The matrix that changes nothing.
pub const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Why a registration was refused, as the protocol names it (§6.2).
#[expect(missing_docs, reason = "named as the protocol's text names them")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    OutOfNamespace,
    CompositeUnsupported,
    HintingUnsupported,
    UnsupportedFormat,
    MalformedPayload,
    PayloadTooLarge,
    OutlineTooLarge,
    NoSpace,
}

impl Refusal {
    /// The reason's name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Refusal::OutOfNamespace => "out_of_namespace",
            Refusal::CompositeUnsupported => "composite_unsupported",
            Refusal::HintingUnsupported => "hinting_unsupported",
            Refusal::UnsupportedFormat => "unsupported_format",
            Refusal::MalformedPayload => "malformed_payload",
            Refusal::PayloadTooLarge => "payload_too_large",
            Refusal::OutlineTooLarge => "outline_too_large",
            Refusal::NoSpace => "no_space",
        }
    }
}

impl Glyph {
    /// About the bytes the glyph takes: its layers, their paths, a path several layers share once, and their stops.
    pub(crate) fn bytes(&self) -> usize {
        let mut paths: Vec<(usize, usize)> = self
            .layers
            .iter()
            .map(|layer| (Arc::as_ptr(&layer.path).cast::<Op>().addr(), layer.path.len()))
            .collect();
        paths.sort_unstable();
        paths.dedup();
        let stops: usize = self
            .layers
            .iter()
            .map(|layer| match &layer.paint {
                Paint::Solid(_) => 0,
                Paint::Linear { gradient, .. } | Paint::Radial { gradient, .. } => gradient.stops.len(),
            })
            .sum();
        std::mem::size_of::<Glyph>()
            + self.layers.len() * std::mem::size_of::<Layer>()
            + paths.iter().map(|(_, ops)| ops).sum::<usize>() * std::mem::size_of::<Op>()
            + stops * std::mem::size_of::<(f32, Color)>()
    }

    /// How the layers use the foreground.
    pub(crate) fn foreground_of(layers: &[Layer]) -> Foreground {
        let painted: Vec<Color> = layers
            .iter()
            .filter(|layer| !matches!(layer.kind, Kind::Clip { .. }))
            .flat_map(|layer| match &layer.paint {
                Paint::Solid(colour) => vec![*colour],
                Paint::Linear { gradient, .. } | Paint::Radial { gradient, .. } => {
                    gradient.stops.iter().map(|(_, colour)| *colour).collect()
                }
            })
            .collect();
        let any = painted.iter().any(|colour| matches!(colour, Color::Foreground(_)));
        let only = painted.iter().all(|colour| *colour == Color::Foreground(1.0))
            && layers.iter().all(|layer| matches!(layer.paint, Paint::Solid(_)));
        match (any, only) {
            (true, true) => Foreground::Only,
            (true, false) => Foreground::Mixed,
            _ => Foreground::None,
        }
    }
}
