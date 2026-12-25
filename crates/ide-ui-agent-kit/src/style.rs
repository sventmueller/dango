//! The shared sizes, fonts and colours of `ide_ui_common::style`, and those only the agent tab uses.

pub use ide_ui_common::colour::{Appearance, Rgb};
pub use ide_ui_common::style::*;

use objc2::rc::Retained;
use objc2_app_kit::{NSControlSize, NSFont};

/// `points`, a size drawn for text of the default size `BODY`, at the text size the user chose for the agent tab.
pub fn chat(points: f64) -> f64 {
    points * crate::text_size::current() / BODY
}

/// Running text of the agent tab.
pub fn chat_body() -> Retained<NSFont> {
    NSFont::systemFontOfSize(chat(BODY))
}

/// Secondary lines of the agent tab: times, status, hints.
pub fn chat_small() -> Retained<NSFont> {
    NSFont::systemFontOfSize(chat(SMALL))
}

/// The control size a control of the size `base` takes at the user's text size: AppKit draws a bezel only in the heights
/// of its control sizes, so the nearest one stands in for the scaled height.
pub fn chat_control_size(base: NSControlSize) -> NSControlSize {
    let mut sizes = vec![
        (NSControlSize::Mini, 16.0),
        (NSControlSize::Small, 20.0),
        (NSControlSize::Regular, 24.0),
        (NSControlSize::Large, 28.0),
    ];
    if objc2::available!(macos = 26.0) {
        sizes.push((NSControlSize::ExtraLarge, 36.0));
    }
    let height = sizes.iter().find(|(size, _)| *size == base).map_or(24.0, |(_, h)| *h);
    let wanted = chat(height);
    sizes
        .into_iter()
        .min_by(|(_, a), (_, b)| f64::total_cmp(&(a - wanted).abs(), &(b - wanted).abs()))
        .map_or(base, |(size, _)| size)
}
