//! The app as the file list reaches it: where a file opens, what follows a change on disk and how the list looks; the
//! rest of a workspace it reaches through `ide_ui_common::workspace_host`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

/// The file lists of the open workspaces.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<crate::view::FileTreeSource>>,
    /// The workspaces whose folder a worker still opens, each with the id its list gets.
    pub(crate) opening: RefCell<HashMap<WorkspaceId, u64>>,
    pub(crate) patience: Option<Duration>,
}

impl State {
    /// A state whose lists wait `patience` for the disk to open their folder before their place shows without them.
    pub fn with_patience(patience: Duration) -> State {
        State {
            patience: Some(patience),
            ..State::default()
        }
    }
}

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

/// The file lists' state, which the app keeps, and how they look.
pub trait StateHost {
    fn state(&self) -> Rc<State>;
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
    /// Whether "Verlauf der Datei" can show the commits that changed `path`, as the menu then offers it (E567).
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

/// What the app hears of a list and its folder.
pub trait EventsHost {
    /// The list [`crate::panel_view`] had none of yet, as the disk took long to open its folder, is there now.
    fn list_ready(&self, workspace: WorkspaceId) {
        let _ = workspace;
    }
    /// Entries of the folders `dirs` came, went or changed on disk, as the open editors follow; told by
    /// [`crate::watch_narrowly`].
    fn files_changed(&self, dirs: &[PathBuf]) {
        let _ = dirs;
    }
    /// The repository at `root` changed in `.git`, as the editors' change marks follow; told by
    /// [`crate::watch_narrowly`].
    fn git_changed(&self, root: &Path) {
        let _ = root;
    }
    /// Something git does not ignore changed below `root`, in the working tree or in `.git`; told by
    /// [`crate::watch_narrowly`].
    fn changed(&self, root: &Path) {
        let _ = root;
    }
    /// Only the files `paths` below `root` changed, no folder and nothing in `.git`, so that a status of those files
    /// alone tells what git sees (E363); a host hands them to `ide_ui_git::files_changed`. Told by
    /// [`crate::watch_narrowly`] in place of [`EventsHost::changed`].
    fn paths_changed(&self, root: &Path, paths: &[PathBuf]) {
        let _ = paths;
        self.changed(root);
    }
}

/// How the list changes files on disk.
pub trait DiskHost {
    /// How the list makes, renames and deletes files below `root` when it is the copy of a remote workspace: on the
    /// server, which has no Trash (E211); `None` for a folder of this Mac.
    fn store(&self, _root: &Path) -> Option<Arc<dyn ide_document::Store>> {
        None
    }
    /// Renames `from` to `to` below `root`, a folder of this Mac, and tells `done` on the main thread; Dango lets the
    /// language servers change what names the file first (E371).
    fn rename(&self, root: &Path, from: &Path, to: &Path, done: Box<dyn FnOnce(std::io::Result<()>)>) {
        let _ = root;
        done(std::fs::rename(from, to));
    }
}

/// What the file list needs of the app beyond the workspace it belongs to.
pub trait Host: StateHost + OpenHost + EventsHost + DiskHost {}

impl<T: StateHost + OpenHost + EventsHost + DiskHost> Host for T {}

ide_ui_common::host_slot! {
    /// Makes `host` the app the file lists belong to; once, before the first list opens.
    pub fn install(Host);
    fn host() expects "the app installs its host before the first file list";
}

pub(crate) fn state_host() -> &'static dyn StateHost {
    host()
}

pub(crate) fn open_host() -> &'static dyn OpenHost {
    host()
}

pub(crate) fn events_host() -> &'static dyn EventsHost {
    host()
}

pub(crate) fn disk_host() -> &'static dyn DiskHost {
    host()
}

pub(crate) fn state() -> Rc<State> {
    host().state()
}
