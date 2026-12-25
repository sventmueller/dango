//! What shows over and beside the terminals: the cover of one that waits for its shell, the bar of a development
//! server and the progress on the Dock icon. What their buttons do they ask of the trait each defines.

mod dev_server;
mod dock;
mod held;

use ide_ui_common::paint;
use ide_window_model::terminals::progress::Tone;
use objc2::rc::Retained;
use objc2_app_kit::NSColor;

pub(crate) use dev_server::{DevServerBanner, OpensPage, above};
pub(crate) use dock::DockProgress;
pub(crate) use held::{AllowsShell, HeldCover};

/// The colour of a ring or bar that says `tone`.
pub(crate) fn tone_color(tone: Tone) -> Retained<NSColor> {
    match tone {
        Tone::Normal => paint::accent(),
        Tone::Error => paint::red(),
        Tone::Paused => paint::yellow(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tone_has_its_colour() {
        assert_eq!(tone_color(Tone::Normal), paint::accent());
        assert_eq!(tone_color(Tone::Error), paint::red());
        assert_eq!(tone_color(Tone::Paused), paint::yellow());
    }
}
