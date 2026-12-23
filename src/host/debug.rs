//! The app as the debugger panel's host.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::workspace_host::WorkspaceId;

use super::AppHost;
use crate::window::WindowController;

impl ide_ui_debug::Host for AppHost {
    fn state(&self) -> Rc<ide_ui_debug::State> {
        self.context().debug().clone()
    }

    fn refresh_editors(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            crate::debug::refresh_editors(&c);
        }
    }

    fn forget_values(&self, window: WorkspaceId) {
        if let Some(c) = self.window(window) {
            crate::debug::forget_values(&c);
        }
    }

    fn front_editor(&self, window: WorkspaceId) -> Option<(Option<PathBuf>, Option<String>)> {
        let c = self.window(window)?;
        let editor = crate::editor::editor_of_tab(&c, c.tabs().selected()?)?;
        let document = editor.document();
        Some((
            document.path().map(Path::to_path_buf),
            document.language().map(|l| l.name().to_string()),
        ))
    }

    fn caret_line(&self, window: WorkspaceId) -> Option<(PathBuf, usize)> {
        let c = self.window(window)?;
        let editor = crate::editor::editor_of_tab(&c, c.tabs().selected()?)?;
        let at = editor.selectedRange().location;
        let document = editor.document();
        let text = document.text();
        let line = text.line_of(text.utf16_to_byte(at.min(text.len_utf16())).ok()?);
        Some((document.path()?.to_path_buf(), line))
    }

    fn reveal_line(&self, window: WorkspaceId, path: &Path, line: usize) {
        let Some(c) = self.window(window) else {
            return;
        };
        crate::remote::open_via_copy(&c, path, move |c, path| reveal_line_in(c, path, line));
    }

    fn open_running(&self, window: WorkspaceId, cwd: &Path, line: String, then: Box<dyn FnOnce(Option<u32>) + Send>) {
        match self.window(window) {
            Some(c) => crate::terminal::open_running(&c, cwd, line, then),
            None => then(None),
        }
    }

    fn server(&self, root: &Path) -> Option<std::sync::Arc<dyn ide_dap::There>> {
        crate::debug::server_of(root)
    }

    fn runs_there(&self, root: &Path) -> Option<bool> {
        crate::debug::runs_there(root)
    }

    fn ask_run_there(&self, root: &Path) {
        ide_ui_remote::ask_run_there(root);
    }

    fn ran_there(&self, root: &Path) {
        ide_ui_remote::sync_in(root, ide_ui_remote::Trigger::CommandEnd);
    }
}

/// Opens `path` in `c`'s window with the caret at the start of `line`, counted from 0.
pub(crate) fn reveal_line_in(c: &WindowController, path: &Path, line: usize) {
    c.tabs().open_file(path);
    // The keyboard focus stays where it is, such as in the list of frames the user goes through.
    crate::editor::with_opened(c, path, move |editor| {
        let at = {
            let document = editor.document();
            let text = document.text();
            let byte = text.offset(line, 0, ide_document::Unit::Utf16).ok();
            byte.and_then(|byte| text.byte_to_utf16(byte).ok())
        };
        if let Some(at) = at {
            editor.setSelectedRange(objc2_foundation::NSRange::new(at, 0));
            editor.scrollRangeToVisible(objc2_foundation::NSRange::new(at, 0));
        }
    });
}
