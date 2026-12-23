//! The commands of the terminal's context menu and when they work.

use splat_i18n::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Copy,
    Paste,
    SelectAll,
    Clear,
    NewTerminalHere,
    ClosePane,
}

/// The context menu, `None` for a separator.
pub(crate) fn menu() -> [Option<(&'static str, Command)>; 8] {
    [
        Some((t("Kopieren"), Command::Copy)),
        Some((t("Einsetzen"), Command::Paste)),
        Some((t("Alles auswählen"), Command::SelectAll)),
        None,
        Some((t("Terminal leeren"), Command::Clear)),
        None,
        Some((t("Neues Terminal hier"), Command::NewTerminalHere)),
        Some((t("Bereich schließen"), Command::ClosePane)),
    ]
}

/// Whether `command` works: copying needs a selection, pasting something the shell takes, the rest a started shell.
pub(crate) fn enabled(command: Command, started: bool, selection: bool, can_paste: impl FnOnce() -> bool) -> bool {
    match command {
        Command::Copy => selection,
        Command::Paste => started && can_paste(),
        Command::SelectAll | Command::Clear => started,
        Command::NewTerminalHere | Command::ClosePane => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_works_as_far_as_the_shell_does() {
        assert!(!enabled(Command::Copy, true, false, || true));
        assert!(!enabled(Command::Paste, false, false, || true));
        assert!(enabled(Command::Paste, true, false, || true));
        assert!(!enabled(Command::Clear, false, false, || true));
        assert!(enabled(Command::NewTerminalHere, false, false, || false));
        assert_eq!(menu().iter().filter(|e| e.is_none()).count(), 2);
    }
}
