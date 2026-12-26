//! The app as the file lists' host (E99): where a file of the tree opens.

use std::path::Path;
use std::rc::Rc;

use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

use crate::window::panes::Side;
use crate::window::{Back, WindowController};

/// The file lists' host, which holds the way back to the app context, so the lists look nothing up (E143).
pub(crate) struct FilesHost(Back);

impl FilesHost {
    /// Installs the host once the app context exists, before any window opens.
    pub(crate) fn install(back: Back) {
        ide_ui_files::install(Box::leak(Box::new(FilesHost(back))));
    }

    fn with<R>(&self, workspace: WorkspaceId, f: impl FnOnce(&WindowController) -> R) -> Option<R> {
        let controller = self.0.with(|cx| cx.windows().get(window_of(workspace).get()))??;
        Some(f(&controller))
    }
}

impl ide_ui_files::StateHost for FilesHost {
    fn state(&self) -> Rc<ide_ui_files::State> {
        self.0.with(|cx| cx.files().clone()).unwrap_or_default()
    }

    fn style(&self) -> ide_ui_files::Style {
        ide_ui_files::Style {
            panes: true,
            outdent: 0.0,
        }
    }
}

impl ide_ui_files::OpenHost for FilesHost {
    fn open_file(&self, workspace: WorkspaceId, path: &Path, preview: bool) {
        self.with(workspace, |controller| {
            if preview {
                controller.tabs().preview_file(path);
            } else {
                controller.tabs().open_file(path);
            }
        });
    }

    fn open_beside(&self, workspace: WorkspaceId, path: &Path, side: ide_ui_files::Side) {
        let side = match side {
            ide_ui_files::Side::Right => Side::Right,
            ide_ui_files::Side::Below => Side::Below,
        };
        self.with(workspace, |controller| controller.tabs().open_file_beside(path, side));
    }

    fn pane_choices(&self, workspace: WorkspaceId) -> Vec<(usize, Option<String>)> {
        self.with(workspace, |controller| controller.panes().choices())
            .unwrap_or_default()
    }

    fn open_in_pane(&self, workspace: WorkspaceId, path: &Path, pane: Option<usize>) {
        self.with(workspace, |controller| controller.tabs().open_file_in_pane(path, pane));
    }

    fn open_as_preview(&self, workspace: WorkspaceId, path: &Path) {
        ide_ui_preview::open_drawing(workspace, path);
    }

    fn open_in_browser_tab(&self, workspace: WorkspaceId, path: &Path) {
        self.with(workspace, |controller| crate::site_preview::open(controller, path));
    }

    fn offers_file_history(&self, workspace: WorkspaceId, path: &Path) -> bool {
        let git = self.0.with(|cx| cx.git().clone());
        git.is_some_and(|git| ide_ui_git::offers_file_history(&git, &Workspace::new(workspace), path))
    }

    fn show_file_history(&self, workspace: WorkspaceId, path: &Path) {
        if let Some(git) = self.0.with(|cx| cx.git().clone()) {
            ide_ui_git::show_file_history(&git, &Workspace::new(workspace), path);
        }
    }

    fn menu_item(&self, mtm: MainThreadMarker, path: &Path) -> Option<Retained<NSMenuItem>> {
        crate::markdown::open_in_splat_item(mtm, path)
    }
}

impl ide_ui_files::EventsHost for FilesHost {}

impl ide_ui_files::DiskHost for FilesHost {
    fn store(&self, root: &Path) -> Option<std::sync::Arc<dyn ide_document::Store>> {
        ide_ui_remote::store_of(root)
    }

    fn rename(&self, root: &Path, from: &Path, to: &Path, done: Box<dyn FnOnce(std::io::Result<()>)>) {
        let (source, target) = (from.to_path_buf(), to.to_path_buf());
        let state = self.0.with(|cx| cx.lsp().clone()).unwrap_or_default();
        ide_ui_lsp::rename_following(
            &state,
            root,
            from,
            to,
            Box::new(move || std::fs::rename(&source, &target)),
            done,
        );
    }
}
