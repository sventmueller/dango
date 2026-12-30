//! How something stands, said by a sign with its words.

use ide_ui_common::paint;
use ide_ui_common::style::symbol;
use ide_ui_common::util::{hide_from_voiceover, ns, symbol_at};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSImageView, NSView};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Good,
    Warning,
    /// Nothing is wrong, but nothing goes on either.
    Quiet,
}

/// The image `named` in the colour of `mood`, before a row whose text says the same.
pub fn sign(mtm: MainThreadMarker, named: &str, mood: Mood) -> Retained<NSImageView> {
    let image = NSImageView::new(mtm);
    image.setImage(symbol_at(named, "", symbol::LARGE).as_deref());
    let colour = match mood {
        Mood::Good => paint::green(),
        Mood::Warning => paint::orange(),
        Mood::Quiet => paint::icon_muted(),
    };
    image.setContentTintColor(Some(&colour));
    hide_from_voiceover(&image);
    image
}

/// The red line of [`super::problem`] that says `why` at once.
pub fn problem_saying(mtm: MainThreadMarker, why: &str) -> Retained<NSView> {
    let problem = super::problem(mtm);
    problem.setStringValue(&ns(why));
    problem.setHidden(false);
    problem.into_super().into_super()
}
