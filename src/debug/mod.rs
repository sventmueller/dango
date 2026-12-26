//! The debugger (B1, E94) as the app reaches it: `ide_ui_debug` by the window, and the parts that live in the
//! editor — breakpoints in the gutter, the paused line with its values, and the rotor "Haltepunkte".

mod editor;
mod rotor;
mod there;

use std::path::Path;

use ide_dap::persisted::ConsoleLine;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

use crate::editor::EditorTextView;
use crate::window::{TabId, WindowController};

pub(crate) use editor::{
    GutterMarks, draw_paused_line, gutter_click, gutter_marks, gutter_menu, hover, paused_in, paused_line,
};
pub(crate) use ide_ui_debug::gutter::{draw as draw_gutter_mark, draw_paused_arrow};
pub(crate) use rotor::attach as attach_rotor;
pub(crate) use there::{runs_there, server_of};

/// Puts the debugger of the window's folder in place, with the breakpoints and watches the project kept.
pub(crate) fn attach(controller: &WindowController) {
    ide_ui_debug::attach(controller.context().debug(), controller.handle());
    if controller.sidebar().shown_panel() == Some(crate::window::Panel::Debug) {
        shown(controller);
    }
}

/// The window shows its Debug panel: the project's launch configurations are read the first time.
pub(crate) fn shown(controller: &WindowController) {
    if let Some(panel) = ide_ui_debug::of(controller.context().debug(), controller.handle()) {
        panel.configure();
    }
}

/// The `.vscode/launch.json` of `root` changed: its configurations are read again if they were.
pub(crate) fn launch_changed(cx: &crate::window::AppContext, root: &Path) {
    ide_ui_debug::launch_changed(cx.debug(), root);
}

/// The user trusts `root` now: its configurations are read and sessions may start.
pub(crate) fn trust_changed(cx: &crate::window::AppContext, root: &Path) {
    ide_ui_debug::trust_changed(cx.debug(), root);
}

/// The window of `controller` closes: its sessions stop, a launched program with them, an attached one let go.
pub(crate) fn window_closed(controller: &WindowController) {
    ide_ui_debug::window_closed(controller.context().debug(), controller.handle());
}

/// The Debug menu of the menu bar; `key` gives each command's shortcut.
pub(crate) fn menu(
    cx: &crate::window::AppContext,
    mtm: MainThreadMarker,
    key: &dyn Fn(&str) -> String,
) -> Retained<NSMenuItem> {
    ide_ui_debug::menu(cx.debug(), mtm, key)
}

/// An edit of `editor`'s text moves the breakpoints of its file along.
pub(crate) fn edited(editor: &EditorTextView, change: &ide_document::Change) {
    editor::edited(editor, change);
}

/// The document `id` of `controller`'s window closes; a console among them is forgotten.
pub(crate) fn closing(controller: &WindowController, id: TabId) {
    ide_ui_debug::closing(controller.context().debug(), controller.handle(), id);
}

/// A debug console as the layout keeps it, which comes back as the finished history of its session, only to read; no
/// session starts.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptConsole {
    /// The name of the session it belonged to.
    pub(crate) title: String,
    /// What it showed, oldest first.
    #[serde(default)]
    pub(crate) history: Vec<ConsoleLine>,
}

impl ide_layout::Kind for KeptConsole {
    const NAME: &'static str = "debug";
}

/// The name and history of the console in tab `id`, for the layout.
pub(crate) fn console_of_tab(controller: &WindowController, id: TabId) -> Option<(String, Vec<ConsoleLine>)> {
    ide_ui_debug::console_of_tab(controller.context().debug(), controller.handle(), id)
}

/// Opens a console that came back with the layout, finished and only to read; no session starts.
pub(crate) fn reopen_console(controller: &WindowController, title: &str, history: Vec<ConsoleLine>) -> bool {
    ide_ui_debug::reopen_console(controller.context().debug(), controller.handle(), title, history)
}

pub(crate) use editor::{forget_values, refresh_editors};

#[cfg(feature = "selftest")]
pub(crate) mod probe;
