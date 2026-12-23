//! What the Containers panel opens in the other parts of its window.

use std::path::Path;

use ide_ui_common::workspace_host::WorkspaceId;

use crate::app_host::AppHost;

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
