//! What the user does in a window while its folder is read: the saved tabs that come back after that leave it as it is.

use std::path::Path;

use crate::window::{TabId, TabKind, WindowController};

/// A window as its saved tabs were asked for, before they come back.
pub(crate) struct Meanwhile {
    /// Whether its folder was still being read.
    late: bool,
    before: Vec<TabId>,
}

/// The documents the user opened before the saved tabs came back.
pub(crate) struct Opened(Vec<TabId>);

impl Meanwhile {
    pub(crate) fn from_now(controller: &WindowController) -> Meanwhile {
        Meanwhile {
            late: controller.folder().is_loading(),
            before: controller.tabs().ids(),
        }
    }

    /// Runs `restore`, which opens the saved tabs, now that the folder is read. A document the user opened in the
    /// meantime stays in front, and a window the user left meanwhile stays behind the one they went to.
    pub(crate) fn put_back(&self, controller: &WindowController, restore: impl FnOnce(&Opened)) {
        let opened = Opened(if self.late { self.opened(controller) } else { Vec::new() });
        let front = controller.tabs().selected().filter(|id| opened.0.contains(id));
        let restore = || {
            controller.restoring().restore_editor_tabs(|| restore(&opened));
            if let Some(front) = front {
                controller.tabs().select(front);
            }
        };
        if self.late && !controller.window().is_some_and(|window| window.isKeyWindow()) {
            controller.tabs().open_in_place(restore);
        } else {
            restore();
        }
    }

    fn opened(&self, controller: &WindowController) -> Vec<TabId> {
        (controller.tabs().documents().into_iter())
            .filter(|document| document.kind != TabKind::Welcome && !self.before.contains(&document.id))
            .map(|document| document.id)
            .collect()
    }
}

impl Opened {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether one of them is the file at `path`.
    pub(crate) fn shows(&self, controller: &WindowController, path: &Path) -> bool {
        !self.is_empty()
            && (controller.tabs().with_key(&path.to_string_lossy())).is_some_and(|open| self.0.contains(&open))
    }
}
