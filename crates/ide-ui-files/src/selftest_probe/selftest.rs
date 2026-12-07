//! What the self-test reads from and does with a workspace's file list, through the code its rows and menu run, and
//! what a `file-icons` scenario needs: a folder with files of many kinds, listed with their logos and symbols.

use std::path::Path;

use ide_ui_common::workspace_host::AsWorkspace;
use objc2::DefinedClass;

/// A file of each kind, as the list sorts them after the one folder.
pub const ICON_FILES: &[&str] = &[
    ".editorconfig",
    ".env",
    ".gitignore",
    "api.proto",
    "app.rb",
    "app.ts",
    "app.tsx",
    "App.vue",
    "build.sh",
    "Cargo.lock",
    "Cargo.toml",
    "CHANGELOG.md",
    "chime.wav",
    "data.csv",
    "Dockerfile",
    "fix.patch",
    "index.html",
    "index.js",
    "index.php",
    "Info.plist",
    "Inter.ttf",
    "intro.mov",
    "lexer.c",
    "lexer.h",
    "LICENSE-MIT",
    "logo.svg",
    "main.dart",
    "main.go",
    "Main.hs",
    "Main.java",
    "Main.kt",
    "main.rs",
    "Makefile",
    "manual.pdf",
    "notes.md",
    "notes.txt",
    "package.json",
    "parser_test.go",
    "photo.png",
    "Program.cs",
    "README.md",
    "release.zip",
    "rustfmt.toml",
    "schema.prisma",
    "schema.sql",
    "site.css",
    "TODO.md",
    "tool.py",
    "View.swift",
    "workflow.yml",
];

/// How many rows the file list of `workspace` shows, `None` while it is not built.
pub fn row_count(workspace: &(impl AsWorkspace + ?Sized)) -> Option<isize> {
    Some(crate::of(&crate::host::state(), workspace)?.row_count())
}

/// The names the rows of the file list of `workspace` show, top to bottom.
pub fn row_names(workspace: &(impl AsWorkspace + ?Sized)) -> Vec<String> {
    let Some(view) = crate::of(&crate::host::state(), workspace).and_then(|panel| panel.outline()) else {
        return Vec::new();
    };
    (0..view.numberOfRows())
        .filter_map(|row| view.itemAtRow(row))
        .filter_map(|item| crate::view::path_of(&item))
        .filter_map(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
        .collect()
}

/// Clicks the row of `path` in the file list of `workspace`, twice for a double click, as the mouse does; whether
/// the list shows a row for it.
pub fn click(workspace: &(impl AsWorkspace + ?Sized), path: &Path, double: bool) -> bool {
    crate::of(&crate::host::state(), workspace).is_some_and(|panel| panel.click(path, double))
}

/// The titles of the context menu of the row of `path` in the file list of `workspace`.
pub fn menu_titles(workspace: &(impl AsWorkspace + ?Sized), path: &Path) -> Vec<String> {
    let Some(panel) = crate::of(&crate::host::state(), workspace) else {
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
pub fn folder_gone(workspace: &(impl AsWorkspace + ?Sized)) -> bool {
    crate::of(&crate::host::state(), workspace).is_some_and(|panel| crate::gone::shown(&panel.0.ivars().page))
}

/// Whether the watcher of the file list of `workspace` runs, which it does only while the list is built.
pub fn watching(workspace: &(impl AsWorkspace + ?Sized)) -> bool {
    crate::of(&crate::host::state(), workspace).is_some_and(|panel| panel.0.ivars().folder.is_watching())
}

/// The checks of the `file-icons` scenario over [`ICON_FILES`]: many different icons, each with an image of a symbol
/// macOS knows. What went wrong, else how many icons.
pub fn icon_check() -> Result<String, String> {
    let kinds: std::collections::HashSet<_> = ICON_FILES.iter().map(|file| ide_ui_icons::icon_of(file)).collect();
    if kinds.len() * 2 <= ICON_FILES.len() {
        return Err(format!("{} icons for {} files", kinds.len(), ICON_FILES.len()));
    }
    let missing: Vec<_> = kinds
        .iter()
        .filter(|icon| ide_ui_icons::template(icon).is_none())
        .map(|icon| icon.id)
        .collect();
    if !missing.is_empty() {
        return Err(format!("no image for {}", missing.join(", ")));
    }
    Ok(format!("{} icons for {} files", kinds.len(), ICON_FILES.len()))
}

/// Makes the file or folder `path` through the file list of `workspace`, as its "Neue Datei …" does once named;
/// whether the list is built. A remote workspace's list makes it on the server and later.
pub fn create(workspace: &(impl AsWorkspace + ?Sized), path: &Path, folder: bool) -> bool {
    let kind = if folder {
        ide_project::files_panel::Kind::Folder
    } else {
        ide_project::files_panel::Kind::File
    };
    let Some(panel) = crate::of(&crate::host::state(), workspace) else {
        return false;
    };
    panel.0.create_entry(path.to_path_buf(), kind);
    true
}

/// Renames `from` to `to` through the file list of `workspace`, as its "Umbenennen …" does once named.
pub fn rename(workspace: &(impl AsWorkspace + ?Sized), from: &Path, to: &Path) -> bool {
    let Some(panel) = crate::of(&crate::host::state(), workspace) else {
        return false;
    };
    panel.0.rename_entry(from.to_path_buf(), to.to_path_buf());
    true
}

/// Deletes `path` through the file list of `workspace` as its "Löschen …" does once the user confirmed.
pub fn delete(workspace: &(impl AsWorkspace + ?Sized), path: &Path) -> bool {
    let Some(panel) = crate::of(&crate::host::state(), workspace) else {
        return false;
    };
    panel.0.delete_confirmed(vec![path.to_path_buf()]);
    true
}
