//! The self-test's hooks of `panel.rs`.

use super::*;

impl ContainersPanel {
    pub(crate) fn path(&self) -> Option<String> {
        self.ivars().path.borrow().clone()
    }

    /// The self-test's build never runs the real `docker` in the background, only a stand-in on the panel's PATH.
    pub(crate) fn may_preload(&self) -> bool {
        self.path().is_some()
    }

    /// Preloads with `path` in place of the login shell's PATH, while the panel stays hidden, for the self-test.
    pub(crate) fn preload_with(&self, path: &std::path::Path) {
        *self.ivars().path.borrow_mut() = Some(format!("{}:/usr/bin:/bin", path.display()));
        self.preload();
    }

    /// Gives the panel `path` in place of the login shell's PATH, for the self-test.
    pub(crate) fn set_path(&self, path: &std::path::Path) {
        self.ivars().started.set(true);
        self.stop_watching();
        *self.ivars().path.borrow_mut() = Some(format!("{}:/usr/bin:/bin", path.display()));
        *self.ivars().reach.borrow_mut() = Reach::Unknown;
        self.ivars().failures.set(0);
        self.refresh();
    }

    pub(crate) fn reach(&self) -> Reach {
        self.ivars().reach.borrow().clone()
    }

    /// Whether a retry waits for the panel to show, for the self-test.
    pub(crate) fn waiting(&self) -> bool {
        self.ivars().waiting.get()
    }

    /// Whether the panel read Docker at all, for the self-test.
    pub(crate) fn started(&self) -> bool {
        self.ivars().started.get()
    }

    /// Reads the containers again as the timer for their ages does, for the self-test.
    pub(crate) fn age_now(&self) {
        self.age();
    }

    pub(crate) fn watching(&self) -> bool {
        self.ivars().events.get().is_some()
    }

    /// The panel's rows as their level, label, detail and look, and the note, for the self-test.
    pub(crate) fn shown(&self) -> (Vec<(usize, String, String, Look)>, String) {
        let rows = self
            .ivars()
            .listing
            .borrow()
            .rows()
            .iter()
            .map(|r| (r.level, r.label.clone(), r.detail.clone(), r.look))
            .collect();
        let note = self
            .ivars()
            .note
            .borrow()
            .as_ref()
            .map(|n| n.stringValue().to_string())
            .unwrap_or_default();
        (rows, note)
    }

    /// Selects the row labelled `label`, for the self-test.
    pub(crate) fn select(&self, label: &str) -> bool {
        let node = {
            let listing = self.ivars().listing.borrow();
            listing.rows().iter().find(|r| r.label == label).map(|r| r.node.clone())
        };
        match (node, self.ivars().table.borrow().as_ref()) {
            (Some(node), Some(table)) => {
                self.ivars().tree.select(table, &[node]);
                table.selectedRow() >= 0
            }
            _ => false,
        }
    }
}
