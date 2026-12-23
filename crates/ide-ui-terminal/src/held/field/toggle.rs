//! The input field's switch (E7, F209) as the window's toolbar shows it for the pane in front: whether the field of a
//! session is on, off, impossible while the shell reports no integration, or out of the way of a full-screen program.
//! The session tells the app when that changes, and the app updates its toolbar.

use std::cell::Cell;

use splat_i18n::t;

/// What the switch shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The field is on and the shell reports its prompts.
    On,
    /// The user turned the field off.
    Off,
    /// The shell reports no prompts, so the field cannot show (OSC 133).
    NoIntegration,
    /// A full-screen program runs: the switch steps aside.
    Hidden,
}

impl Look {
    /// The look for a field that is `enabled`, in a shell that has `integration`, behind a program that may be
    /// `full_screen`.
    pub(crate) fn of(enabled: bool, integration: bool, full_screen: bool) -> Look {
        match (full_screen, integration, enabled) {
            (true, _, _) => Look::Hidden,
            (false, false, _) => Look::NoIntegration,
            (false, true, true) => Look::On,
            (false, true, false) => Look::Off,
        }
    }

    /// The switch's name, as its label and its symbol's description.
    pub fn name() -> &'static str {
        t("Eingabefeld")
    }

    /// The switch's tool tip, which also names it for VoiceOver.
    pub fn tool_tip(self) -> &'static str {
        match self {
            Look::On => t("Eingabefeld an"),
            Look::Off | Look::Hidden => t("Eingabefeld aus"),
            Look::NoIntegration => t("Eingabefeld aus: Die Shell meldet keine Integration (OSC 133)"),
        }
    }
}

/// The look a session's switch had when the app last heard of it.
#[derive(Default)]
pub(crate) struct FieldToggle {
    shown: Cell<Option<Look>>,
}

impl FieldToggle {
    /// Shows `look`; whether that changed it, which the app then has to hear of.
    pub(crate) fn show(&self, look: Look) -> bool {
        self.shown.replace(Some(look)) != Some(look)
    }

    pub(crate) fn shown(&self) -> Option<Look> {
        self.shown.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_follows_the_setting_the_integration_and_the_screen() {
        assert_eq!(Look::of(true, true, false), Look::On);
        assert_eq!(Look::of(false, true, false), Look::Off);
        assert_eq!(Look::of(true, false, false), Look::NoIntegration);
        assert_eq!(Look::of(false, false, false), Look::NoIntegration);
        assert_eq!(Look::of(true, true, true), Look::Hidden);
    }
}
