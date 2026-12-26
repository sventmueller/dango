//! What the self-test reads from and does with the file list of a workspace: plain answers about the rows it shows
//! and the actions of its rows and menus, carried out through the code a click runs.

use std::path::Path;

use ide_ui_common::workspace_host::AsWorkspace;
use objc2::DefinedClass;
use objc2_app_kit::NSOutlineView;

use crate::{FileTree, State};

/// The names the rows of the file list of `workspace` show, top to bottom.
pub fn row_names(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Vec<String> {
    let Some(view) = crate::of(state, workspace).and_then(|panel| panel.outline()) else {
        return Vec::new();
    };
    (0..view.numberOfRows())
        .filter_map(|row| crate::view::path_at(&view, row))
        .filter_map(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
        .collect()
}

/// Clicks the row of `path` in the file list of `workspace`, twice for a double click, as the mouse does; whether
/// the list shows a row for it.
pub fn click(state: &State, workspace: &(impl AsWorkspace + ?Sized), path: &Path, double: bool) -> bool {
    crate::of(state, workspace).is_some_and(|panel| panel.click(path, double))
}

/// The titles of the context menu of the row of `path` in the file list of `workspace`.
pub fn menu_titles(state: &State, workspace: &(impl AsWorkspace + ?Sized), path: &Path) -> Vec<String> {
    let Some(panel) = crate::of(state, workspace) else {
        return Vec::new();
    };
    let kind = if path.is_dir() {
        ide_project::files_panel::Kind::Folder
    } else {
        ide_project::files_panel::Kind::File
    };
    let entries = panel
        .0
        .ivars()
        .model
        .borrow_mut()
        .open_menu(Some(path), Some(kind), &[]);
    entries
        .into_iter()
        .filter_map(|entry| match entry {
            ide_project::files_panel::MenuEntry::Item { title, .. } => Some(title.to_string()),
            ide_project::files_panel::MenuEntry::Separator => None,
        })
        .collect()
}

/// Whether the file list of `workspace` says that its folder is gone.
pub fn folder_gone(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> bool {
    crate::of(state, workspace).is_some_and(|panel| crate::gone::shown(&panel.0.ivars().page))
}

/// Whether the watcher of the file list of `workspace` runs, which it does only while the list is built.
pub fn watching(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> bool {
    crate::of(state, workspace).is_some_and(|panel| panel.0.ivars().folder.is_watching())
}

/// Makes the file or folder `path` through the file list of `workspace`, as its "Neue Datei …" does once named;
/// whether the list is built. The file is there later: on this Mac's disk, or on the server for a remote workspace.
pub fn create(state: &State, workspace: &(impl AsWorkspace + ?Sized), path: &Path, folder: bool) -> bool {
    let kind = if folder {
        ide_project::files_panel::Kind::Folder
    } else {
        ide_project::files_panel::Kind::File
    };
    let Some(panel) = crate::of(state, workspace) else {
        return false;
    };
    panel.0.create_entry(path.to_path_buf(), kind);
    true
}

/// Renames `from` to `to` through the file list of `workspace`, as its "Umbenennen …" does once named.
pub fn rename(state: &State, workspace: &(impl AsWorkspace + ?Sized), from: &Path, to: &Path) -> bool {
    let Some(panel) = crate::of(state, workspace) else {
        return false;
    };
    panel.0.rename_entry(from.to_path_buf(), to.to_path_buf());
    true
}

/// Deletes `path` through the file list of `workspace` as its "Löschen …" does once the user confirmed.
pub fn delete(state: &State, workspace: &(impl AsWorkspace + ?Sized), path: &Path) -> bool {
    let Some(panel) = crate::of(state, workspace) else {
        return false;
    };
    panel.0.delete_confirmed(vec![path.to_path_buf()]);
    true
}

/// Moves `path` to the Trash through the context menu of its row in the file list of `workspace`.
pub fn trash(state: &State, workspace: &(impl AsWorkspace + ?Sized), path: &Path) -> bool {
    let offered = menu_titles(state, workspace, path);
    let Some(panel) = crate::of(state, workspace) else {
        return false;
    };
    panel.0.command(ide_project::files_panel::Command::Trash);
    offered
        .iter()
        .any(|title| title == splat_i18n::t("In den Papierkorb legen"))
}

/// The row of `path` in `outline`, the outline view of a file list or folder tree.
pub fn row_of(outline: &NSOutlineView, path: &Path) -> Option<isize> {
    (0..outline.numberOfRows()).find(|row| crate::view::path_at(outline, *row).is_some_and(|shown| shown == path))
}

pub fn tree_rows(tree: &FileTree) -> isize {
    tree.row_count()
}

/// Selects the row of `path` in `tree`, as a click on it does.
pub fn select(tree: &FileTree, path: &Path) {
    tree.select(path);
}

/// Clicks the row of `path` in `tree`, twice for a double click; whether the tree shows a row for it.
pub fn click_row(tree: &FileTree, path: &Path, double: bool) -> bool {
    tree.click(path, double)
}

/// The titles of the menu an Option-Shift click on a file in `tree` opens, for the panes `panes`.
pub fn pane_menu_titles(tree: &FileTree, panes: &[(usize, Option<String>)]) -> Vec<String> {
    tree.pane_menu_titles(panes)
}

/// Clicks the row of `path` in `tree` with Option, which opens a file beside the document in front; whether the
/// click took a file.
pub fn option_click(tree: &FileTree, path: &Path) -> bool {
    tree.option_click(path)
}

/// Picks the pane numbered `number` from the Option-Shift menu of the file `path` in `tree`, or 0 for a window tab.
pub fn choose_pane(tree: &FileTree, path: &Path, number: isize) {
    tree.choose_pane(path, number);
}
