//! The self-test's hooks of `shortcuts.rs`.

use objc2::Message;

use super::*;

fn tab() -> Option<Retained<ShortcutsSettings>> {
    let shown = crate::selftest_probe::shown()?;
    Some(shown.built().controller.ivars().shortcuts.clone())
}

fn place(tab: &ShortcutsSettings, command: &str) -> Option<usize> {
    tab.ivars()
        .rows
        .borrow()
        .iter()
        .position(|row| row.command.id() == command)
}

/// What the row of `command` shows: its button's title, whether the default can come back, and the note, if any.
pub(crate) fn row(command: &str) -> Option<(String, bool, Option<String>)> {
    let tab = tab()?;
    let at = place(&tab, command)?;
    let rows = tab.ivars().rows.borrow();
    let row = rows.get(at)?;
    let note = &tab.ivars().note;
    let said = (!note.isHidden()).then(|| note.stringValue().to_string());
    Some((row.button.title().to_string(), !row.reset.isHidden(), said))
}

/// The button of `command` that shows its shortcut, `clear` its button that clears it, `reset` the default's.
pub(crate) fn button(command: &str, which: &str) -> Option<Retained<NSButton>> {
    let tab = tab()?;
    let at = place(&tab, command)?;
    let rows = tab.ivars().rows.borrow();
    let row = rows.get(at)?;
    Some(match which {
        "clear" => row.clear.retain(),
        "reset" => row.reset.retain(),
        _ => row.button.retain(),
    })
}
