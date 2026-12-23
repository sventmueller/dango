//! The Containers panel (B33, E136) as the app reaches it: `ide_ui_containers` by the window, with the app context's
//! state handed along (E143), and the app as the panel's host.

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::workbench::Panel;
use ide_ui_common::workspace_host::WorkspaceId;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

use crate::context::AppContext;
use crate::host::AppHost;
use crate::window::WindowController;

impl ide_ui_containers::TrustHost for AppHost {
    fn is_trusted(&self, root: &Path) -> bool {
        crate::trust::is_trusted_from(self.back(), root)
    }
}

impl ide_ui_containers::SidebarHost for AppHost {
    fn shown_panel(&self, workspace: WorkspaceId) -> Option<Panel> {
        self.window(workspace)?.sidebar().shown_panel()
    }

    fn symbol_hidden(&self, panel: Panel) -> bool {
        crate::window::symbol_hidden(panel)
    }
}

impl ide_ui_containers::OpenHost for AppHost {
    fn open_passing(&self, workspace: WorkspaceId, cwd: &Path, title: &str, line: String) {
        if let Some(c) = self.window(workspace) {
            crate::terminal::open_passing(&c, cwd, title, line);
        }
    }

    fn open_page(&self, workspace: WorkspaceId, url: &str) {
        if let Some(c) = self.window(workspace) {
            crate::remote::open_page(&c, url);
        }
    }
}

impl ide_ui_containers::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_containers::State> {
        self.context().containers().clone()
    }
}

/// The window shows a folder: its panel reads Docker, whether or not the folder is trusted.
pub(crate) fn attach(controller: &WindowController) {
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    let remote = crate::window::remote_of(controller);
    ide_ui_containers::attach(controller.context().containers(), controller.handle(), root, remote);
}

/// The window shows its Containers panel: the panel watches Docker from now on.
pub(crate) fn shown(controller: &WindowController) {
    ide_ui_containers::shown(controller.context().containers(), controller.handle());
}

/// The user let the remote workspace `root` run programs on its server: its panels read Docker there (E216).
pub(crate) fn trust_changed(cx: &AppContext, root: &Path) {
    ide_ui_containers::trust_changed(cx.containers(), root);
}

/// The window's folder closes: its panel stops watching Docker and goes.
pub(crate) fn window_closed(controller: &WindowController) {
    ide_ui_containers::window_closed(controller.context().containers(), controller.handle());
}

/// The Containers menu between Debug and Window (E101).
pub(crate) fn menu(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    ide_ui_containers::menu(mtm)
}

/// Whether the Containers menu's `item` applies in `controller`'s window.
pub(crate) fn validate(controller: &WindowController, item: &NSMenuItem) -> bool {
    ide_ui_containers::validate(controller.context().containers(), controller.handle(), item)
}

/// Does the command of menu item `tag` in `controller`'s window.
pub(crate) fn perform(controller: &WindowController, tag: isize) {
    ide_ui_containers::perform(controller.context().containers(), controller.handle(), tag);
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
