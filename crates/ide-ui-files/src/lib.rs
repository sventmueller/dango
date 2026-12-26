//! The file list of a workspace: the folder tree of its base path, read one folder at a time as the user opens it,
//! with new files and folders, renaming, the Trash (on a server: deleting after a question) and the Finder in its
//! context menu. A click opens a file in the preview tab, a double click in a tab of its own, where the app has panes
//! Option in one of them (E145); the model in `ide_project::files_panel` decides, the view draws, the controller
//! carries out (E98).
//!
//! The list of a workspace lives from [`panel_view`] until [`detach`]. [`panel_view`] follows the disk by itself
//! through [`watch_narrowly`]; an app that shares its folder with other parts hands it to [`attach`] instead.

mod controller;
mod folder;
mod gone;
mod header;
mod host;
mod hover;
mod line;
mod menu;
mod pane_choice;
mod panel;
mod server;
mod view;

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::NSView;

use ide_ui_common::workspace_host::AsWorkspace;

pub use folder::{Folder, Follower, Listing};
pub use host::{DiskHost, EventsHost, Host, OpenHost, Side, Style, StyleHost, install};
pub use panel::{FileTree, attach, detach, of, show_ignored_changed, watch_narrowly};
pub use view::State;

#[cfg(feature = "selftest")]
pub mod probe;

/// The view of the workspace's file list, built for its base path the first time, which starts its watcher, and the
/// same view after; `None` once the workspace closed or its folder cannot be read, and while the disk takes long to
/// open it, after which [`EventsHost::list_ready`] says that the view is there. `events` hears what the watcher sees.
pub fn panel_view(
    state: &Rc<State>,
    workspace: &(impl AsWorkspace + ?Sized),
    events: &'static dyn EventsHost,
) -> Option<Retained<NSView>> {
    Some(panel::attach_watching(state, workspace.as_workspace(), events)?.page())
}

/// The buttons of the title row of the workspace's file list, once [`panel_view`] built it.
pub fn panel_accessory(state: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Option<Retained<NSView>> {
    Some(panel::of(state, workspace)?.buttons())
}
