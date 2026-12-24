//! The terminal's switches as an app keeps them in the user's settings file of `ide-core`; an app with a settings file
//! of its own, such as Tapa, has them there.

use ide_core::settings::{Declared, Key, Sharing};
use serde::{Deserialize, Serialize};

use crate::settings::{CursorStyle, Font, OptionAsMeta, Terminal};

/// The settings this module declares, for the app's registry of every setting.
pub const SETTINGS: &[Declared] = &[
    OPTION_AS_META.declared(),
    TERMINAL_INPUT_FIELD.declared(),
    TERMINAL_INPUT_VIM.declared(),
    TERMINAL_SUGGESTIONS.declared(),
    TERMINAL_MENU_AS_YOU_TYPE.declared(),
    TERMINAL_HIGHLIGHTING.declared(),
    TERMINAL_UNDERLINE_ERRORS.declared(),
    TERMINAL_BLOCKS.declared(),
    TERMINAL_PASTE_PROTECTION.declared(),
    TERMINAL_COPY_ON_SELECT.declared(),
    TERMINAL_FONT.declared(),
    TERMINAL_LINE_HEIGHT.declared(),
    TERMINAL_LIGATURES.declared(),
    TERMINAL_CURSOR.declared(),
    TERMINAL_CURSOR_BLINK.declared(),
    TERMINAL_SCROLLBACK.declared(),
];

/// Which ⌥ keys are Meta for every key in the terminal, instead of typing the characters the keyboard layout puts on
/// them.
pub const OPTION_AS_META: Key<MetaKeys> = Key::user("optionAsMeta", Sharing::Shared, || MetaKeys(OptionAsMeta::None));

/// [`OptionAsMeta`] as the settings file holds it: `false` and `true` for none and both, as the versions before the
/// sides wrote and still read it on another Mac, else the side's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredMetaKeys", into = "StoredMetaKeys")]
pub struct MetaKeys(pub OptionAsMeta);

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredMetaKeys {
    Switch(bool),
    Side(OptionAsMeta),
}

impl From<StoredMetaKeys> for MetaKeys {
    fn from(stored: StoredMetaKeys) -> MetaKeys {
        MetaKeys(match stored {
            StoredMetaKeys::Switch(false) => OptionAsMeta::None,
            StoredMetaKeys::Switch(true) => OptionAsMeta::Both,
            StoredMetaKeys::Side(side) => side,
        })
    }
}

impl From<MetaKeys> for StoredMetaKeys {
    fn from(keys: MetaKeys) -> StoredMetaKeys {
        match keys.0 {
            OptionAsMeta::None => StoredMetaKeys::Switch(false),
            OptionAsMeta::Both => StoredMetaKeys::Switch(true),
            side => StoredMetaKeys::Side(side),
        }
    }
}

/// New terminals start with the input field below the screen (E199, Tapa's E7).
pub const TERMINAL_INPUT_FIELD: Key<bool> = Key::user("terminalInputField", Sharing::Shared, || false);

/// Vim's keys in the terminal's input field.
pub const TERMINAL_INPUT_VIM: Key<bool> = Key::user("terminalInputVim", Sharing::Shared, || false);

/// Suggestions while typing in a terminal, and the command most likely next without input.
pub const TERMINAL_SUGGESTIONS: Key<bool> = Key::user("terminalSuggestions", Sharing::Shared, || true);

/// The completion menu opens by itself while typing at a terminal's prompt without the input field.
pub const TERMINAL_MENU_AS_YOU_TYPE: Key<bool> = Key::user("terminalMenuAsYouType", Sharing::Shared, || true);

/// The parts of a command in the terminal's input field in colours of their own.
pub const TERMINAL_HIGHLIGHTING: Key<bool> = Key::user("terminalHighlighting", Sharing::Shared, || true);

/// A command the shell cannot run underlined in the terminal's input field.
pub const TERMINAL_UNDERLINE_ERRORS: Key<bool> = Key::user("terminalUnderlineErrors", Sharing::Shared, || true);

/// Every command in a terminal marked as a block with its output, exit code and duration.
pub const TERMINAL_BLOCKS: Key<bool> = Key::user("terminalBlocks", Sharing::Shared, || false);

/// A paste into a terminal that would run commands or press keys shows first.
pub const TERMINAL_PASTE_PROTECTION: Key<bool> = Key::user("terminalPasteProtection", Sharing::Shared, || true);

/// A selection in a terminal goes to the pasteboard as soon as it is made.
pub const TERMINAL_COPY_ON_SELECT: Key<bool> = Key::user("terminalCopyOnSelect", Sharing::Shared, || false);

/// The family of the terminal's font, as the Font Book shows it.
pub const TERMINAL_FONT: Key<String> = Key::user("terminalFont", Sharing::Shared, || Font::default().family);

/// The height of the terminal's lines, as a multiple of the font's own.
pub const TERMINAL_LINE_HEIGHT: Key<f64> =
    Key::user("terminalLineHeight", Sharing::Shared, || Font::default().line_height);

/// The least and the greatest line height the settings offer.
pub const LINE_HEIGHTS: (f64, f64) = (0.8, 2.0);

/// `height` within [`LINE_HEIGHTS`]; the font's own for what is no number.
pub fn line_height_in_range(height: f64) -> f64 {
    if height.is_finite() {
        height.clamp(LINE_HEIGHTS.0, LINE_HEIGHTS.1)
    } else {
        Font::default().line_height
    }
}

/// Ligatures in the terminal where its font has them.
pub const TERMINAL_LIGATURES: Key<bool> = Key::user("terminalLigatures", Sharing::Shared, || true);

/// The shape of the terminal's cursor unless a program asks for another.
pub const TERMINAL_CURSOR: Key<CursorStyle> = Key::user("terminalCursor", Sharing::Shared, || CursorStyle::Block);

/// Whether the terminal's cursor blinks.
pub const TERMINAL_CURSOR_BLINK: Key<bool> = Key::user("terminalCursorBlink", Sharing::Shared, || true);

/// The most lines of history a terminal keeps.
pub const MOST_SCROLLBACK: usize = 100_000;

/// How many lines of history a new terminal keeps.
pub const TERMINAL_SCROLLBACK: Key<usize> =
    Key::user("terminalScrollback", Sharing::Shared, || Terminal::default().scrollback);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meta_keys_read_the_former_switch_and_write_it_where_it_says_enough() {
        for (stored, side) in [
            ("false", OptionAsMeta::None),
            ("true", OptionAsMeta::Both),
            ("\"left\"", OptionAsMeta::Left),
            ("\"right\"", OptionAsMeta::Right),
        ] {
            assert_eq!(serde_json::from_str::<MetaKeys>(stored).unwrap(), MetaKeys(side));
            assert_eq!(serde_json::to_string(&MetaKeys(side)).unwrap(), stored);
        }
        assert_eq!(
            serde_json::from_str::<MetaKeys>("\"both\"").unwrap(),
            MetaKeys(OptionAsMeta::Both)
        );
    }

    #[test]
    fn a_side_applies_only_while_its_key_is_held() {
        assert!(OptionAsMeta::Left.applies(true, false) && !OptionAsMeta::Left.applies(false, true));
        assert!(OptionAsMeta::Right.applies(false, true) && !OptionAsMeta::Right.applies(true, false));
        assert!(OptionAsMeta::Both.applies(false, false) && !OptionAsMeta::None.applies(true, true));
    }
}
