//! Sizes, spacing, fonts and colours of the app's views, and those of the AI tab. System colours throughout, as Apple's
//! guidelines ask; an agent's own colour only tells its tabs apart in the tab bar, made to keep its contrast in every
//! appearance.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSFont, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_markdown::highlight::Token;
use splat_markdown::palette;

use crate::colour::{Appearance, Rgb, dynamic};
pub use crate::colour::{accent, appearance_of};
use crate::constant;

/// The size of running text in the timeline.
pub const BODY: f64 = 13.0;
/// The size of code, commands and output.
pub const CODE: f64 = 12.0;
/// The size of secondary lines: timestamps, status, hints.
pub const SMALL: f64 = 11.0;

/// The size of headings of panels, sheets and popovers.
pub const HEADING: f64 = 13.0;
/// The size of titles of rows and small popovers.
pub const LABEL: f64 = 12.0;
/// The size of a page's heading in the browser tab.
pub const PAGE_HEADING: f64 = 15.0;
/// The size of the quick open field.
pub const FIELD_LARGE: f64 = 17.0;
/// The size of the search field of the terminal's command palette.
pub const FIELD_SEARCH: f64 = 20.0;
/// The size of the code a device login asks to type in.
pub const LOGIN_CODE: f64 = 24.0;
/// The size of the welcome tab's title.
pub const DISPLAY: f64 = 28.0;

/// Point sizes of SF Symbols in buttons.
pub mod symbol {
    /// The close button of a tab.
    pub const TAB_CLOSE: f64 = 9.0;
    /// Buttons inside a row or beside a line of text.
    pub const INLINE: f64 = 11.0;
    /// Buttons in panel headers and the AI tab's header.
    pub const SMALL: f64 = 13.0;
    /// Buttons of the browser tab's bar.
    pub const MEDIUM: f64 = 14.0;
    /// Buttons of the activity bar.
    pub const LARGE: f64 = 16.0;
}

/// The size of the symbol above a place without content.
pub const EMPTY_SYMBOL: f64 = 28.0;
/// The width at which the explanation of a place without content wraps.
pub const EXPLANATION_WIDTH: f64 = 200.0;

/// The frame a tab's or sheet's view starts with, before Auto Layout or its container gives it its size.
pub const START_FRAME: NSRect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 400.0));

/// The height of a row in a file list, the file tree and the Git panel's lists.
pub const ROW_HEIGHT: f64 = 22.0;

/// The spacing scale for stack views and gaps between controls.
#[expect(missing_docs, reason = "the steps of a scale, which their names and values say")]
pub mod space {
    pub const NONE: f64 = 0.0;
    pub const HAIR: f64 = 1.0;
    pub const XXS: f64 = 2.0;
    pub const TIGHT: f64 = 3.0;
    pub const XS: f64 = 4.0;
    pub const SNUG: f64 = 5.0;
    pub const S: f64 = 6.0;
    pub const M: f64 = 8.0;
    pub const L: f64 = 10.0;
    pub const XL: f64 = 12.0;
    pub const XXL: f64 = 14.0;
    pub const SECTION: f64 = 16.0;
    pub const GROUP: f64 = 24.0;
}

/// The system's small control font, which follows the user's text size.
pub fn small_system() -> Retained<NSFont> {
    NSFont::systemFontOfSize(NSFont::smallSystemFontSize())
}

/// The system font at the size of running text.
pub fn body() -> Retained<NSFont> {
    NSFont::systemFontOfSize(BODY)
}

/// The semibold system font at `size`.
pub fn bold(size: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, constant!(NSFontWeightSemibold))
}

/// The system font of medium weight at `size`.
pub fn medium(size: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, constant!(NSFontWeightMedium))
}

/// The system font at the size of secondary lines.
pub fn small() -> Retained<NSFont> {
    NSFont::systemFontOfSize(SMALL)
}

/// The monospaced system font at `size`.
pub fn mono(size: f64) -> Retained<NSFont> {
    NSFont::monospacedSystemFontOfSize_weight(size, constant!(NSFontWeightRegular))
}

thread_local! {
    static TOKEN_COLORS: RefCell<HashMap<Token, Retained<NSColor>>> = RefCell::new(HashMap::new());
    static ACCENT: RefCell<Option<Retained<NSColor>>> = const { RefCell::new(None) };
}

/// Claude's terracotta as it is in light and dark.
pub const TERRACOTTA: Rgb = Rgb(0xD9, 0x77, 0x57);

/// The colour of a code token in the current appearance, splat's palette.
pub fn token_color(token: Token) -> Retained<NSColor> {
    TOKEN_COLORS.with(|cache| {
        cache
            .borrow_mut()
            .entry(token)
            .or_insert_with(|| dynamic(move |appearance| palette::color(token, appearance)))
            .clone()
    })
}

/// Claude's terracotta, darker with Increase Contrast so text and borders keep their contrast.
pub fn terracotta() -> Retained<NSColor> {
    ACCENT.with(|accent| {
        accent
            .borrow_mut()
            .get_or_insert_with(|| {
                dynamic(|appearance| match appearance {
                    Appearance::LightHighContrast => Rgb(0xA8, 0x4A, 0x2E),
                    Appearance::DarkHighContrast => Rgb(0xF0, 0x9A, 0x7E),
                    Appearance::Light | Appearance::Dark => TERRACOTTA,
                })
            })
            .clone()
    })
}

/// The background of inline code, code blocks and output boxes.
pub fn code_background() -> Retained<NSColor> {
    NSColor::quaternarySystemFillColor()
}

/// The background of a removed line of a diff.
pub fn removed_background() -> Retained<NSColor> {
    NSColor::systemRedColor().colorWithAlphaComponent(0.16)
}

/// The background of an added line of a diff.
pub fn added_background() -> Retained<NSColor> {
    NSColor::systemGreenColor().colorWithAlphaComponent(0.16)
}
