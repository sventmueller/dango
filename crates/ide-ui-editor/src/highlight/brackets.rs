//! Brackets coloured by their depth (E351): three system colours in turn, and red for one that certainly has no
//! partner. Each keeps 3:1 against the editor's background, 4.5:1 with Increase Contrast (E66).

use ide_document::syntax::{BracketDepth, Partner};
use ide_ui_common::colour::{Rgb, accent};
use objc2::rc::Retained;
use objc2_app_kit::NSColor;

/// Apple's system blue, purple and orange in light mode.
const DEPTHS: [Rgb; 3] = [Rgb(0x00, 0x7A, 0xFF), Rgb(0xAF, 0x52, 0xDE), Rgb(0xFF, 0x95, 0x00)];
/// Apple's system red in light mode.
const MISSING: Rgb = Rgb(0xFF, 0x3B, 0x30);

/// The colour of `bracket`; none while it is not decided whether it has a partner.
pub(super) fn color(bracket: &BracketDepth) -> Option<Retained<NSColor>> {
    match bracket.partner {
        Partner::Found => {
            let index = usize::try_from(bracket.depth.saturating_sub(1)).unwrap_or(0) % DEPTHS.len();
            Some(accent(DEPTHS[index]))
        }
        Partner::Missing => Some(accent(MISSING)),
        Partner::Unknown => None,
    }
}
