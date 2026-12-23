//! What the views over and beside a terminal ask of its window.

use objc2::rc::Weak;

use crate::terminal_views::{AllowsShell, OpensPage};
use crate::window::WindowController;

/// The window of a terminal.
pub(super) struct OfWindow(Weak<WindowController>);

impl OfWindow {
    pub(super) fn new(controller: &WindowController) -> Box<OfWindow> {
        Box::new(OfWindow(Weak::from(controller)))
    }
}

impl AllowsShell for OfWindow {
    fn runs_there(&self) -> bool {
        (self.0.load()).is_some_and(|controller| crate::window::remote_of(&controller).is_some())
    }

    fn allow(&self) {
        let Some(controller) = self.0.load() else { return };
        if let Some(remote) = crate::window::remote_of(&controller) {
            ide_ui_remote::ask_run_there(&remote.base);
        } else if let Some(root) = controller.folder().project_root() {
            crate::window::trust_folder(&controller, &root);
        }
    }
}

impl OpensPage for OfWindow {
    fn open(&self, url: &str) {
        if let Some(controller) = self.0.load() {
            crate::remote::open_page(&controller, url);
        }
    }
}
