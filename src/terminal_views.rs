//! What shows over and beside the terminals: the cover of one that waits for its shell, the bar of a development
//! server and the progress on the Dock icon. What their buttons do they ask of the trait each defines.

mod dev_server;
mod dock;
mod held;

use ide_window_model::terminals::progress::Tone;
use objc2::rc::Retained;
use objc2_app_kit::NSColor;

pub(crate) use dev_server::{DevServerBanner, OpensPage, above};
pub(crate) use dock::DockProgress;
pub(crate) use held::{AllowsShell, HeldCover};

/// The colour of a ring or bar that says `tone`.
pub(crate) fn tone_color(tone: Tone) -> Retained<NSColor> {
    match tone {
        Tone::Normal => NSColor::controlAccentColor(),
        Tone::Error => NSColor::systemRedColor(),
        Tone::Paused => NSColor::systemYellowColor(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tone_has_its_colour() {
        assert_eq!(tone_color(Tone::Normal), NSColor::controlAccentColor());
        assert_eq!(tone_color(Tone::Error), NSColor::systemRedColor());
        assert_eq!(tone_color(Tone::Paused), NSColor::systemYellowColor());
    }
}
