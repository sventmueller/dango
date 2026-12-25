//! Fonts and the colours of code, which follow Light, Dark and Increase Contrast by themselves.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSFont, NSFontManager, NSFontTraitMask, NSFontWeightBold, NSFontWeightRegular};
use splat_markdown::code::CodeToken;
use splat_markdown::highlight::Token;

pub use ide_ui_common::style::{mono as code_font, token_color as palette_color};

use crate::util::constant;

thread_local! {
    static STYLED_FONTS: RefCell<HashMap<(u64, Emphasis), Retained<NSFont>>> = RefCell::new(HashMap::new());
}

/// Whether a code font is bold and italic, as Markdown's source asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Emphasis {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
}

impl Emphasis {
    pub(crate) const PLAIN: Emphasis = Emphasis {
        bold: false,
        italic: false,
    };
    #[cfg(feature = "lsp")]
    pub(crate) const ITALIC: Emphasis = Emphasis {
        bold: false,
        italic: true,
    };
}

/// `points`, drawn beside code of the default size, beside code of `font_size`.
pub(crate) fn beside_code(points: f64, font_size: f64) -> f64 {
    points * font_size / ide_core::settings::keys::FONT_SIZE.default_value()
}

/// The code font at `size` with `emphasis`; the same width as the plain one.
pub(crate) fn styled_code_font(size: f64, emphasis: Emphasis) -> Retained<NSFont> {
    let Emphasis { bold, italic } = emphasis;
    STYLED_FONTS.with(|cache| {
        cache
            .borrow_mut()
            .entry((size.to_bits(), emphasis))
            .or_insert_with(|| {
                let weight = if bold {
                    constant!(NSFontWeightBold)
                } else {
                    constant!(NSFontWeightRegular)
                };
                let font = NSFont::monospacedSystemFontOfSize_weight(size, weight);
                match objc2::MainThreadMarker::new().filter(|_| italic) {
                    Some(mtm) => NSFontManager::sharedFontManager(mtm)
                        .convertFont_toHaveTrait(&font, NSFontTraitMask::ItalicFontMask),
                    None => font,
                }
            })
            .clone()
    })
}

/// Whether `appearance` is one of increased contrast.
#[cfg(feature = "lsp")]
pub(super) fn increased_contrast(appearance: &objc2_app_kit::NSAppearance) -> bool {
    use splat_markdown::palette::Appearance;
    matches!(
        ide_ui_common::style::appearance_of(appearance),
        Appearance::LightHighContrast | Appearance::DarkHighContrast
    )
}

/// The colour of `token`, resolved per appearance with splat's palette (7:1 contrast).
pub(crate) fn token_color(token: CodeToken) -> Retained<NSColor> {
    palette_color(Token::from(token))
}
