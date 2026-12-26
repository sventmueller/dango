//! The app as the file list reaches it: where a file opens, what follows a change on disk and how the list looks; the
//! rest of a workspace it reaches through `ide_ui_common::workspace_host`.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ide_ui_common::workspace_host::WorkspaceId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

/// How an app's file lists look and what they offer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Files open in panes: "Daneben öffnen" and "Darunter öffnen" in the menu, Option-click and Option-Shift-click.
    pub panes: bool,
    /// How far the folder tree reaches past the page's leading edge, so that its icons start below the panel's title.
    pub outdent: f64,
}

/// Where a file opens beside the document in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Right,
    Below,
}

/// How the file lists look.
pub trait StyleHost {
    fn style(&self) -> Style;
    /// Whether the list shows files that git ignores and hidden ones, dimmed.
    fn show_ignored(&self) -> bool {
        false
    }
}

/// Where the app opens a file of the list.
pub trait OpenHost {
    /// Opens `path` in a tab of `workspace`, in the workspace's preview tab with `preview`.
    fn open_file(&self, workspace: WorkspaceId, path: &Path, preview: bool);
    /// Opens `path` at `side` of the document in front of `workspace`.
    fn open_beside(&self, workspace: WorkspaceId, path: &Path, side: Side) {
        let _ = side;
        self.open_file(workspace, path, false);
    }
    /// The panes of the tab in front of `workspace`, each by its number and the title of the document in it.
    fn pane_choices(&self, workspace: WorkspaceId) -> Vec<(usize, Option<String>)> {
        let _ = workspace;
        Vec::new()
    }
    /// Opens `path` in the pane numbered `pane` of the tab in front of `workspace`, or in a tab of its own without one.
    fn open_in_pane(&self, workspace: WorkspaceId, path: &Path, pane: Option<usize>) {
        let _ = pane;
        self.open_file(workspace, path, false);
    }
    /// "Als Vorschau öffnen": shows the drawing of the SVG file `path`.
    fn open_as_preview(&self, workspace: WorkspaceId, path: &Path);
    /// "Im Browser-Tab öffnen": shows the page `path` in a browser tab of `workspace`.
    fn open_in_browser_tab(&self, workspace: WorkspaceId, path: &Path);
    /// Whether "Verlauf der Datei" can show the commits that changed `path`, as the menu then offers it.
    fn offers_file_history(&self, workspace: WorkspaceId, path: &Path) -> bool {
        let _ = (workspace, path);
        false
    }
    /// "Verlauf der Datei": shows the commits that changed `path` in a tab of `workspace`.
    fn show_file_history(&self, workspace: WorkspaceId, path: &Path) {
        let _ = (workspace, path);
    }
    /// A further item of the context menu of `path`, such as "In Splat öffnen".
    fn menu_item(&self, mtm: MainThreadMarker, path: &Path) -> Option<Retained<NSMenuItem>> {
        let _ = (mtm, path);
        None
    }
}

/// What an app hears whose lists watch their folder themselves, as [`crate::panel_view`] and
/// [`crate::watch_narrowly`] have them do.
pub trait EventsHost: Sync {
    /// The list [`crate::panel_view`] had none of yet, as the disk took long to open its folder, is there now.
    fn list_ready(&self, workspace: WorkspaceId);
    /// Entries of the folders `dirs` came, went or changed on disk, as the open editors follow.
    fn files_changed(&self, dirs: &[PathBuf]);
    /// The repository at `root` changed in `.git`, as the editors' change marks follow.
    fn git_changed(&self, root: &Path);
    /// Something git does not ignore changed below `root`, in the working tree or in `.git`.
    fn changed(&self, root: &Path);
    /// Only the files `paths` below `root` changed, no folder and nothing in `.git`, so that a status of those files
    /// alone tells what git sees; a host hands them to `ide_ui_git::files_changed`. Told in place of
    /// [`EventsHost::changed`].
    fn paths_changed(&self, root: &Path, paths: &[PathBuf]) {
        let _ = paths;
        self.changed(root);
    }
}

/// How the list changes files on disk.
pub trait DiskHost {
    /// How the list makes, renames and deletes files below `root` when it is the copy of a remote workspace: on the
    /// server, which has no Trash; `None` for a folder of this Mac.
    fn store(&self, root: &Path) -> Option<Arc<dyn ide_document::Store>>;
    /// Renames `from` to `to` below `root`, a folder of this Mac, never over something else there, and tells `done` on
    /// the main thread; an app with language servers lets them change what names the file first.
    fn rename(&self, root: &Path, from: &Path, to: &Path, done: Box<dyn FnOnce(std::io::Result<()>)>) {
        let _ = root;
        let Some(mtm) = ide_core::main_thread::marker() else {
            return;
        };
        let (from, to) = (from.to_path_buf(), to.to_path_buf());
        let done = Rc::new(Cell::new(Some(done)));
        let told = done.clone();
        let taken = ide_ui_common::disk::asked_here(
            mtm,
            &ide_core::lane::DISK,
            "renaming a file",
            move || ide_core::atomic_write::rename_new(&from, &to),
            move |result| {
                if let Some(done) = told.take() {
                    done(result);
                }
            },
        );
        if !taken && let Some(done) = done.take() {
            done(Err(ide_document::store::refused()));
        }
    }
}

/// What the file list needs of the app beyond the workspace it belongs to.
pub trait Host: StyleHost + OpenHost + DiskHost {}

impl<T: StyleHost + OpenHost + DiskHost> Host for T {}

ide_ui_common::host_slot! {
    /// Makes `host` the app the file lists belong to; once, before the first list opens.
    pub fn install(Host);
    fn host() expects "the app installs its host before the first file list";
}

pub(crate) fn style_host() -> &'static dyn StyleHost {
    host()
}

pub(crate) fn open_host() -> &'static dyn OpenHost {
    host()
}

pub(crate) fn disk_host() -> &'static dyn DiskHost {
    host()
}
