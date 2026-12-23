//! The context menu of a terminal view: the terminal's own commands and the entries the app adds.

mod model;

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem, NSPasteboard};

use self::model::Command;
use crate::view::TerminalView;
use ide_ui_common::util::{item, separator, set_target};

pub(crate) fn build(view: &TerminalView) -> Retained<NSMenu> {
    let mtm = view.mtm();
    let menu = NSMenu::new(mtm);
    for entry in model::menu() {
        match entry {
            Some((title, command)) => {
                let entry = item(mtm, title, Some(action(command)), "");
                set_target(&entry, view);
                menu.addItem(&entry);
            }
            None => menu.addItem(&separator(mtm)),
        }
    }
    let added = crate::host::menu_host().context_items(view.id());
    if !added.is_empty() {
        menu.addItem(&separator(mtm));
    }
    for added in added {
        let entry = item(mtm, &added.title, Some(added.action), "");
        entry.setTag(isize::try_from(view.id()).unwrap_or(-1));
        menu.addItem(&entry);
    }
    menu
}

/// Whether `item` works in `view` now; an item of another menu does.
pub(crate) fn validate(view: &TerminalView, item: &NSMenuItem) -> bool {
    let Some(command) = item.action().and_then(command) else {
        return true;
    };
    let process = &view.ivars().process;
    let selection = command == Command::Copy && process.selected_text().is_some();
    model::enabled(command, process.started(), selection, || {
        crate::clip::accepts(&NSPasteboard::generalPasteboard())
    })
}

/// The action of the menu item for `command`.
fn action(command: Command) -> Sel {
    match command {
        Command::Copy => sel!(copy:),
        Command::Paste => sel!(paste:),
        Command::SelectAll => sel!(selectAll:),
        Command::Clear => sel!(termClear:),
        Command::NewTerminalHere => sel!(termNewHere:),
        Command::ClosePane => sel!(termClosePane:),
    }
}

/// The command a menu item's `action` stands for.
fn command(action: Sel) -> Option<Command> {
    model::menu()
        .into_iter()
        .flatten()
        .map(|(_, command)| command)
        .find(|&command| self::action(command) == action)
}
