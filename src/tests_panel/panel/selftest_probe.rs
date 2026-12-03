//! The self-test's hooks of `panel.rs`.

use super::*;

impl TestsPanel {
    /// The panel's rows as their indentation, label and state, for the self-test.
    pub(crate) fn shown(&self) -> Vec<(usize, String, State)> {
        self.ivars()
            .rows
            .borrow()
            .iter()
            .map(|r| (r.level, r.label.clone(), r.state))
            .collect()
    }

    /// Whether the panel shows its tree rather than the hint that no test ran yet, for the self-test.
    pub(crate) fn tree_shown(&self) -> bool {
        self.ivars()
            .scroll
            .borrow()
            .as_ref()
            .is_some_and(|scroll| !scroll.isHidden())
    }

    /// The tools the panel found, for the self-test.
    pub(crate) fn tools_found(&self) -> Vec<Tool> {
        self.ivars().tools.borrow().iter().map(|(tool, _)| *tool).collect()
    }

    /// The failed asserts the board marks in `path`, for the self-test.
    pub(crate) fn failures_in(&self, path: &std::path::Path) -> Vec<(u32, String)> {
        self.ivars().board.borrow().failures_in(path)
    }

    /// Whether a run goes on or is about to start, for the self-test.
    pub(crate) fn running(&self) -> bool {
        !self.ivars().runs.borrow().is_empty() || self.ivars().starting.get() > 0
    }
}
