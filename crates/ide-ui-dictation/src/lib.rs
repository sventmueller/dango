//! Dictation into the agent composer and the editor through lowspeak (E13): one recording at a time, bound to the text
//! field that had the focus when it started, its text inserted at that field's cursor as one undo step. See
//! docs/dictation.md.
//!
//! The app registers each field as a `DictationField` and answers through `Host` what the dictations need of it: their
//! state, the choices, the keys' store and the shortcut; the crate knows no editor and no agent tab. Without the
//! feature `engine` only this file remains, so builds without dictation never compile lowspeak's whisper.cpp. How the
//! menu writes the dictation's shortcut:
//!
//! ```
//! assert_eq!(ide_ui_dictation::written_shortcut("cmd+shift+d"), "⇧⌘D");
//! ```

#[cfg(feature = "engine")]
mod hub;
#[cfg(all(feature = "engine", feature = "selftest"))]
pub mod probe;

#[cfg(feature = "engine")]
pub use hub::*;

/// A text field that dictation goes into, as the app sees it.
pub trait DictationField {
    /// Shows `text` in the window the field was in, for a dictation whose field closed; whether there was one.
    fn notice(&self, text: &str) -> bool;
    /// Whether the field takes text though no window shows it, as that of a tab behind another one; the text of a
    /// dictation goes to the clipboard where it does not.
    fn is_open(&self) -> bool;
    /// A dictation into the field began or ended.
    fn changed(&self) {}
    /// Sends what the field holds, once the text of a dictation ended by [`send_in`](crate::send_in) is in it.
    fn send(&self) {}
}

/// The shortcut `binding`, such as "cmd+shift+d", as macOS writes shortcuts; empty for one without a key or with an
/// unknown modifier. The key may be `+`.
pub fn written_shortcut(binding: &str) -> String {
    let (modifiers, key) = match binding.strip_suffix('+') {
        Some(rest) if rest.is_empty() || rest.ends_with('+') => (rest.trim_end_matches('+'), "+"),
        _ => binding.rsplit_once('+').unwrap_or(("", binding)),
    };
    let modifiers: Vec<&str> = modifiers.split('+').filter(|m| !m.is_empty()).collect();
    let glyphs = [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")];
    if key.is_empty() || !modifiers.iter().all(|m| glyphs.iter().any(|(name, _)| name == m)) {
        return String::new();
    }
    let mut written: String = glyphs
        .iter()
        .filter(|(name, _)| modifiers.contains(name))
        .map(|(_, glyph)| *glyph)
        .collect();
    written.push_str(&key.to_uppercase());
    written
}

#[cfg(test)]
mod tests {
    use super::written_shortcut;

    #[test]
    fn a_shortcut_is_written_in_the_order_of_macos_and_one_without_key_not_at_all() {
        assert_eq!(written_shortcut("shift+cmd+alt+ctrl+d"), "⌃⌥⇧⌘D");
        assert_eq!(written_shortcut("f5"), "F5");
        assert_eq!(written_shortcut(""), "");
        assert_eq!(written_shortcut("hyper+d"), "");
        assert_eq!(written_shortcut("cmd++"), "⌘+");
        assert_eq!(written_shortcut("+"), "+");
    }
}
