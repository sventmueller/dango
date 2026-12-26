//! The context menu of the tree: the entries the model offers for the rows chosen, and the app's own after them.

use std::path::PathBuf;

use ide_project::files_panel::{Command, MenuEntry};
use ide_ui_common::util::{item, separator, set_target};
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSOutlineView};

use crate::host::{open_host, state_host};
use crate::view::{FileTreeSource, path_of};

impl FileTreeSource {
    /// Fills `menu` for the row clicked and the rows selected.
    pub(crate) fn fill_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        let mtm = self.mtm();
        let Some(view) = self.outline() else {
            return;
        };
        let path = view.itemAtRow(view.clickedRow()).and_then(|item| path_of(&item));
        let entries = self.menu_opens(path.as_deref(), &selected_paths(&view));
        let panes = state_host().style().panes;
        let history = path
            .as_deref()
            .is_some_and(|path| open_host().offers_file_history(self.ivars().workspace, path));
        let offered = |entry: &MenuEntry| (panes || !opens_beside(entry)) && (history || !shows_history(entry));
        for entry in entries.into_iter().filter(offered) {
            let MenuEntry::Item {
                title,
                command,
                enabled,
            } = entry
            else {
                menu.addItem(&separator(mtm));
                continue;
            };
            let entry = item(mtm, title, Some(action(command)), "");
            set_target(&entry, self);
            entry.setEnabled(enabled);
            menu.addItem(&entry);
        }
        if let Some(entry) = path.as_deref().and_then(|path| open_host().menu_item(mtm, path)) {
            menu.addItem(&separator(mtm));
            menu.addItem(&entry);
        }
        menu.setAutoenablesItems(false);
    }
}

/// Whether `entry` opens a file beside or below the document in front.
fn opens_beside(entry: &MenuEntry) -> bool {
    matches!(
        entry,
        MenuEntry::Item {
            command: Command::OpenBeside | Command::OpenBelow,
            ..
        }
    )
}

/// Whether `entry` shows the history of a file.
fn shows_history(entry: &MenuEntry) -> bool {
    matches!(
        entry,
        MenuEntry::Item {
            command: Command::FileHistory,
            ..
        }
    )
}

/// The paths of the selected rows, top to bottom.
fn selected_paths(view: &NSOutlineView) -> Vec<PathBuf> {
    let rows = view.selectedRowIndexes();
    let mut paths = Vec::new();
    let mut row = rows.firstIndex();
    while row != objc2_foundation::NSNotFound.cast_unsigned() {
        if let Some(path) = isize::try_from(row)
            .ok()
            .and_then(|row| view.itemAtRow(row))
            .and_then(|item| path_of(&item))
        {
            paths.push(path);
        }
        row = rows.indexGreaterThanIndex(row);
    }
    paths
}

/// The action of the menu item for `command`.
fn action(command: Command) -> Sel {
    match command {
        Command::OpenBeside => sel!(ideOpenBesideClicked:),
        Command::OpenBelow => sel!(ideOpenBelowClicked:),
        Command::OpenAsPreview => sel!(ideOpenAsPreview:),
        Command::OpenInBrowserTab => sel!(ideOpenInBrowserTab:),
        Command::NewFile => sel!(ideNewFile:),
        Command::NewFolder => sel!(ideNewFolder:),
        Command::Reveal => sel!(ideRevealInFinder:),
        Command::CopyPath => sel!(ideCopyPath:),
        Command::CopyRelativePath => sel!(ideCopyRelativePath:),
        Command::FileHistory => sel!(ideShowFileHistory:),
        Command::Rename => sel!(ideRename:),
        Command::Trash => sel!(ideMoveToTrash:),
        Command::Delete => sel!(ideDelete:),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: [Command; 13] = [
        Command::OpenBeside,
        Command::OpenBelow,
        Command::OpenAsPreview,
        Command::OpenInBrowserTab,
        Command::NewFile,
        Command::NewFolder,
        Command::Reveal,
        Command::CopyPath,
        Command::CopyRelativePath,
        Command::FileHistory,
        Command::Rename,
        Command::Trash,
        Command::Delete,
    ];

    #[test]
    fn only_the_pane_entries_open_beside_the_document_in_front() {
        let entry = |command| MenuEntry::Item {
            title: "",
            command,
            enabled: true,
        };
        let beside: Vec<Command> = COMMANDS.into_iter().filter(|c| opens_beside(&entry(*c))).collect();
        assert_eq!(beside, [Command::OpenBeside, Command::OpenBelow]);
        assert!(!opens_beside(&MenuEntry::Separator));
        assert!(opens_beside(&MenuEntry::Item {
            title: "",
            command: Command::OpenBelow,
            enabled: false,
        }));
    }

    #[test]
    fn each_command_has_an_action_of_its_own() {
        let actions: Vec<Sel> = COMMANDS.into_iter().map(action).collect();
        for (n, one) in actions.iter().enumerate() {
            assert!(actions[n + 1..].iter().all(|other| other != one), "{one:?}");
        }
        assert_eq!(action(Command::OpenBeside), sel!(ideOpenBesideClicked:));
    }
}
