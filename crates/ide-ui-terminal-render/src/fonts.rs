//! The terminal's faces at one size with the fonts that fill in what they lack, and the cell they fill.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use objc2::rc::Retained;
use objc2::{ClassType, msg_send};
use objc2_app_kit::{NSFont, NSFontWeightBold, NSFontWeightRegular};
use objc2_core_foundation::{CFIndex, CFRange, CFRetained, CFString, CGAffineTransform};
use objc2_core_graphics::CGGlyph;
use objc2_core_text::{CTFont, CTFontOrientation, CTFontSymbolicTraits, CTFontUIFontType};
use unicode_width::UnicodeWidthChar as _;

use crate::face::Face;
use crate::metrics::Metrics;
use crate::shape::{self, Shaped, Typography};
use crate::shape_cache::ShapeCache;
use crate::{constant, ns};

/// The four faces come first in the font list, fallback fonts after them.
pub(crate) const FACES: usize = 4;

/// A glyph in one of the fonts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// The index of its font in `Fonts`.
    pub font: usize,
    /// The glyph in its font.
    pub glyph: CGGlyph,
    /// How far it moves the pen.
    pub advance: f64,
}

/// The terminal's faces at one size, the fonts that fill in characters they lack, and the glyphs found so far.
pub struct Fonts {
    /// Tells these fonts from any made before, for caches of what was drawn with them.
    pub id: u64,
    fonts: RefCell<Vec<CFRetained<CTFont>>>,
    fallback_names: RefCell<Vec<String>>,
    glyphs: RefCell<HashMap<(char, Face), Option<Glyph>>>,
    typography: Typography,
    shaped: RefCell<ShapeCache>,
    /// The size of a cell and where the text sits in it.
    pub metrics: Metrics,
}

impl Fonts {
    /// The system's monospaced faces at `size` points for a screen with `scale` pixels per point.
    pub fn new(size: f64, scale: f64) -> Fonts {
        Fonts::with_family("", size, scale)
    }

    /// The faces of `family` at `size` points; the system's monospaced ones when the family is not installed or
    /// is SF Mono, which the system hands out only by its weight.
    pub fn with_family(family: &str, size: f64, scale: f64) -> Fonts {
        Fonts::styled(family, size, scale, &Typography::default())
    }

    /// The faces of `family` at `size` points, set with the features and axes of `typography` (F13).
    pub fn styled(family: &str, size: f64, scale: f64, typography: &Typography) -> Fonts {
        let named = (!family.is_empty() && family != "SF Mono")
            .then(|| NSFont::fontWithName_size(&ns(family), size))
            .flatten()
            .map(bridged);
        let (regular, bold) = match named {
            Some(regular) => {
                let bold = bold_of(&regular);
                (regular, bold)
            }
            None => (
                system_mono(size, constant!(NSFontWeightRegular)),
                system_mono(size, constant!(NSFontWeightBold)),
            ),
        };
        let italic = shape::styled(italic_of(&regular), typography, false);
        let bold_italic = shape::styled(italic_of(&bold), typography, true);
        let regular = shape::styled(regular, typography, false);
        let bold = shape::styled(bold, typography, true);
        let metrics = measure(&regular, scale.max(1.0));
        static MADE: AtomicU64 = AtomicU64::new(0);
        Fonts {
            id: MADE.fetch_add(1, Ordering::Relaxed),
            fonts: RefCell::new(vec![regular, bold, italic, bold_italic]),
            fallback_names: RefCell::new(vec![]),
            glyphs: RefCell::new(HashMap::new()),
            typography: typography.clone(),
            shaped: RefCell::new(ShapeCache::default()),
            metrics,
        }
    }

    /// Text is shaped before it is drawn.
    pub fn shapes(&self) -> bool {
        self.typography.shapes()
    }

    /// `text` shaped in `face`, one character per cell; none where shaping needs another font.
    pub(crate) fn shaped(&self, text: &str, face: Face) -> Option<Rc<[Shaped]>> {
        let key = ShapeCache::key(face, text);
        if let Some(found) = self.shaped.borrow_mut().find(key, face, text) {
            return found;
        }
        let advance = self.glyph('M', face).map_or(self.metrics.cell_width, |m| m.advance);
        let found: Option<Rc<[Shaped]>> = shape::shape(&self.font(face.index()), text, advance).map(Into::into);
        self.shaped.borrow_mut().keep(key, face, text, found.clone());
        found
    }

    pub fn font(&self, index: usize) -> CFRetained<CTFont> {
        self.fonts.borrow()[index].clone()
    }

    /// The glyph for `c` in `face`, from a fallback font where the face lacks it.
    pub fn glyph(&self, c: char, face: Face) -> Option<Glyph> {
        if let Some(found) = self.glyphs.borrow().get(&(c, face)) {
            return *found;
        }
        let found = self.find(c, face);
        self.glyphs.borrow_mut().insert((c, face), found);
        found
    }

    fn find(&self, c: char, face: Face) -> Option<Glyph> {
        let mut units = [0u16; 2];
        let units = &*c.encode_utf16(&mut units);
        let primary = self.font(face.index());
        if let Some(glyph) = glyph_in(&primary, units) {
            return Some(Glyph {
                font: face.index(),
                glyph,
                advance: advance_of(&primary, glyph),
            });
        }
        // From SF Mono, Core Text falls back to emoji for symbols such as Claude's ⏺, unless U+FE0E asks for text.
        let narrow = c.width() == Some(1);
        let text = CFString::from_str(&if narrow { format!("{c}\u{fe0e}") } else { c.to_string() });
        let range = CFRange {
            location: 0,
            length: CFIndex::try_from(units.len() + usize::from(narrow)).unwrap_or(1),
        };
        // SAFETY: The range covers the string, which holds the character and the selector after a narrow one.
        let fallback = unsafe { primary.for_string(&text, range) };
        let glyph = glyph_in(&fallback, units)?;
        Some(Glyph {
            font: self.add_fallback(fallback.clone()),
            glyph,
            advance: advance_of(&fallback, glyph),
        })
    }

    /// The PostScript name of the regular face, for `covers` on another thread.
    pub fn regular_name(&self) -> String {
        // SAFETY: A font always has a PostScript name.
        unsafe { self.font(0).post_script_name() }.to_string()
    }

    fn add_fallback(&self, font: CFRetained<CTFont>) -> usize {
        // SAFETY: A font always has a PostScript name.
        let name = unsafe { font.post_script_name() }.to_string();
        let mut names = self.fallback_names.borrow_mut();
        if let Some(index) = names.iter().position(|known| *known == name) {
            return FACES + index;
        }
        names.push(name);
        self.fonts.borrow_mut().push(font);
        FACES + names.len() - 1
    }
}

/// Whether the font named `name` (a PostScript name) or a font Core Text falls back to from it draws `c`, as the
/// Glyph Protocol's query asks; LastResort's placeholders do not count. Core Text may be used from any thread.
pub fn covers(name: &str, c: char) -> bool {
    let mut units = [0u16; 2];
    let units = &*c.encode_utf16(&mut units);
    // SAFETY: A null matrix keeps the font's own.
    let font = unsafe { CTFont::with_name(&CFString::from_str(name), 12.0, std::ptr::null()) };
    if glyph_in(&font, units).is_some() {
        return true;
    }
    let text = CFString::from_str(c.encode_utf8(&mut [0; 4]));
    let range = CFRange {
        location: 0,
        length: CFIndex::try_from(units.len()).unwrap_or(1),
    };
    // SAFETY: The range covers the string, which holds the one character.
    let fallback = unsafe { font.for_string(&text, range) };
    // SAFETY: A font always has a PostScript name.
    let fallback_name = unsafe { fallback.post_script_name() }.to_string();
    fallback_name != "LastResort" && glyph_in(&fallback, units).is_some()
}

fn system_mono(size: f64, weight: f64) -> CFRetained<CTFont> {
    // AppKit now and then answers nil when several threads ask for the system font at once.
    // SAFETY: The class method takes a size and a weight, both CGFloat, and returns an autoreleased font or nil.
    let font: Option<Retained<NSFont>> =
        unsafe { msg_send![NSFont::class(), monospacedSystemFontOfSize: size, weight: weight] };
    font.map(bridged).unwrap_or_else(|| {
        // SAFETY: No language picks the system's.
        let fixed = unsafe { CTFont::new_ui_font_for_language(CTFontUIFontType::UserFixedPitch, size, None) }
            // SAFETY: A null matrix keeps the font's own.
            .unwrap_or_else(|| unsafe { CTFont::with_name(&CFString::from_str("Menlo"), size, std::ptr::null()) });
        if weight > 0.0 { bold_of(&fixed) } else { fixed }
    })
}

/// The bold of `font`, or the font itself where its family has none.
fn bold_of(font: &CFRetained<CTFont>) -> CFRetained<CTFont> {
    let bold = CTFontSymbolicTraits::BoldTrait;
    // SAFETY: A null matrix keeps the font's own.
    let found = unsafe { font.copy_with_symbolic_traits(0.0, std::ptr::null(), bold, bold) };
    found.unwrap_or_else(|| font.clone())
}

fn bridged(font: Retained<NSFont>) -> CFRetained<CTFont> {
    let raw = Retained::into_raw(font).cast::<CTFont>();
    // SAFETY: NSFont and CTFont are toll-free bridged, so the NSFont's reference is one to the same CTFont, which the
    // pointer from `into_raw` is never null for.
    unsafe { CFRetained::from_raw(NonNull::new_unchecked(raw)) }
}

/// The italic of `font`, or the font slanted where its family has none.
fn italic_of(font: &CTFont) -> CFRetained<CTFont> {
    let italic = CTFontSymbolicTraits::ItalicTrait;
    // SAFETY: A null matrix keeps the font's own.
    let found = unsafe { font.copy_with_symbolic_traits(0.0, std::ptr::null(), italic, italic) };
    found.unwrap_or_else(|| {
        let slant = CGAffineTransform {
            a: 1.0,
            b: 0.0,
            c: 0.21,
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
        };
        // SAFETY: The matrix lives on the stack for the length of the call.
        unsafe { font.copy_with_attributes(0.0, &raw const slant, None) }
    })
}

fn glyph_in(font: &CTFont, units: &[u16]) -> Option<CGGlyph> {
    let mut glyphs: [CGGlyph; 2] = [0; 2];
    let count = CFIndex::try_from(units.len()).ok()?;
    // SAFETY: Both buffers hold at least `units.len()` entries, which is one or two.
    let mapped =
        unsafe { font.glyphs_for_characters(NonNull::from(units).cast(), NonNull::from(&mut glyphs).cast(), count) };
    (mapped && glyphs[0] != 0).then_some(glyphs[0])
}

fn advance_of(font: &CTFont, glyph: CGGlyph) -> f64 {
    let mut glyph = glyph;
    // SAFETY: One glyph, and a null buffer for the advances asks only for the total.
    unsafe {
        font.advances_for_glyphs(
            CTFontOrientation::Horizontal,
            NonNull::from(&mut glyph),
            std::ptr::null_mut(),
            1,
        )
    }
}

fn measure(font: &CTFont, scale: f64) -> Metrics {
    // SAFETY: Metric getters of a valid font.
    let (ascent, descent, leading, underline, thickness, x_height) = unsafe {
        (
            font.ascent(),
            font.descent(),
            font.leading(),
            font.underline_position(),
            font.underline_thickness(),
            font.x_height(),
        )
    };
    let snap = |value: f64| (value * scale).round() / scale;
    let advance = glyph_in(font, &[u16::from(b'M')]).map_or(ascent * 0.6, |glyph| advance_of(font, glyph));
    let cell_width = snap(advance).max(1.0 / scale);
    let cell_height = ((ascent + descent + leading) * scale).ceil() / scale;
    let baseline = snap((cell_height - ascent - descent) / 2.0 + ascent);
    let stroke = (thickness * scale).round().max(1.0) / scale;
    let underline = snap(-underline - stroke / 2.0).clamp(0.0, (cell_height - baseline - stroke).max(0.0));
    Metrics {
        cell_width,
        cell_height,
        baseline,
        underline,
        stroke,
        strike: x_height / 2.0,
        scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_counts_the_font_and_its_fallbacks_but_not_last_resort() {
        let name = Fonts::new(13.0, 2.0).regular_name();
        assert!(covers(&name, 'A'));
        assert!(covers(&name, '漢'), "from a fallback font");
        assert!(!covers(&name, '\u{100000}'), "no font has the registration block");
    }

    #[test]
    fn a_narrow_symbol_is_text_and_a_wide_one_stays_an_emoji() {
        let fonts = Fonts::new(13.0, 2.0);
        let coloured = |c: char| {
            let glyph = fonts.glyph(c, Face::Regular).unwrap();
            // SAFETY: Reading the traits of a font these fonts keep.
            unsafe { fonts.font(glyph.font).symbolic_traits() }.contains(CTFontSymbolicTraits::ColorGlyphsTrait)
        };
        for c in "⏺✳⏸☑✔◼".chars() {
            assert!(!coloured(c), "{c}");
        }
        assert!(coloured('\u{1f600}') && coloured('\u{231a}'));
    }
}
