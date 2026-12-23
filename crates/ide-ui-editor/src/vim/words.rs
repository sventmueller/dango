//! What the Vim mode says in the user's language: its notes and the names of its modes.

use ide_vim::{Mode, Note};
use splat_i18n::{t, tf};

/// What `note` says in the user's language: Vim's words, with Vim's error number where Vim has the message so that
/// `:help` finds it.
pub(super) fn say(note: &Note) -> String {
    match note {
        Note::PatternNotFound(pattern) => tf("E486: Muster nicht gefunden: {}", &[pattern.as_str()]),
        Note::NoPreviousPattern => t("E35: Kein vorheriger regulärer Ausdruck").to_string(),
        Note::InvalidPattern { pattern, detail } => {
            ide_core::diag::report("a Vim pattern", detail);
            tf("E383: Unzulässiges Suchmuster: {}", &[pattern.as_str()])
        }
        Note::UnsupportedCommand(command) => tf("Befehl nicht unterstützt: {}", &[command.as_str()]),
        Note::NoWordUnderCursor => t("E348: Keine Zeichenkette unter dem Cursor").to_string(),
        Note::NoSelection => t("Keine Auswahl").to_string(),
        Note::MarkNotSet => t("E20: Markierung nicht gesetzt").to_string(),
        Note::ReadOnly => t("E21: Kann keine Änderungen machen").to_string(),
        Note::NoPreviousMacro => t("E748: Kein bereits verwendetes Register").to_string(),
        Note::UnsupportedRegister => t("E354: Ungültiger Registername").to_string(),
        Note::InvalidDigraph(first, second) => tf("Unbekannter Digraph: {}", &[&format!("{first}{second}")]),
        Note::Other(detail) => {
            ide_core::diag::report("a Vim command", detail);
            t("Das kann der Vim-Modus nicht").to_string()
        }
    }
}

pub(super) fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => t("NORMAL"),
        Mode::Insert => t("EINFÜGEN"),
        Mode::Replace => t("ERSETZEN"),
        Mode::Visual => t("VISUELL"),
        Mode::VisualLine => t("VISUELL ZEILE"),
        Mode::VisualBlock => t("VISUELL BLOCK"),
        Mode::Prompt => "",
    }
}
