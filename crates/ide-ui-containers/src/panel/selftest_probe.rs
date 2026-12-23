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
        *self.ivars().path.borrow_mut() = Some(format!("{}:/usr/bin:/bin", path.display()));
        let steps = self.ivars().flow.borrow_mut().begin_anew(&self.now());
        self.carry_out(steps);
    }

    pub(crate) fn reach(&self) -> Reach {
        self.flow().reach().clone()
    }

    /// Whether a retry waits for the panel to show, for the self-test.
    pub(crate) fn waiting(&self) -> bool {
        self.flow().is_waiting()
    }

    /// Whether the panel read Docker at all, for the self-test.
    pub(crate) fn started(&self) -> bool {
        self.flow().is_started()
    }

    /// Reads the containers again as the timer for their ages does, for the self-test.
    pub(crate) fn age_now(&self) {
        let timer = self.flow().ages_timer();
        if let Some(timer) = timer {
            self.tell(Event::Due(timer));
        }
    }

    pub(crate) fn watching(&self) -> bool {
        self.flow().is_watching()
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
        let key = self.ivars().listing.borrow().labelled(label);
        match (key, self.ivars().table.borrow().as_ref()) {
            (Some(key), Some(table)) => {
                self.ivars().tree.select(table, &[key]);
                table.selectedRow() >= 0
            }
            _ => false,
        }
    }
}
