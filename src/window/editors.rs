//! The window an editor shows in.

use ide_ui_common::workbench::window_of;
use ide_ui_editor::EditorTextView;
use objc2::rc::Retained;

use super::WindowController;

pub(crate) trait EditorWindow {
    /// The controller of the editor's workspace while it is open.
    fn controller(&self) -> Option<Retained<WindowController>>;
}

impl EditorWindow for EditorTextView {
    fn controller(&self) -> Option<Retained<WindowController>> {
        super::by_id(window_of(self.workspace_id()))
    }
}
