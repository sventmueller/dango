//! Brackets coloured by their depth (E351): the theme's hues or three system colours in turn, and red for one that
//! certainly has no partner. Each keeps 3:1 against the editor's background, 4.5:1 with Increase Contrast (E66).

use ide_document::syntax::{BracketDepth, Partner};
use ide_ui_common::colour::{Rgb, accent, nested};
use objc2::rc::Retained;
use objc2_app_kit::NSColor;

/// Apple's system red in light mode.
const MISSING: Rgb = Rgb(0xFF, 0x3B, 0x30);

/// The colour of `bracket`; none while it is not decided whether it has a partner.
pub(super) fn color(bracket: &BracketDepth) -> Option<Retained<NSColor>> {
    match bracket.partner {
        Partner::Found => Some(nested(usize::try_from(bracket.depth.saturating_sub(1)).unwrap_or(0))),
        Partner::Missing => Some(accent(MISSING)),
        Partner::Unknown => None,
    }
}
