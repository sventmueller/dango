//! Where a command of the Leitstand runs, and what the view it starts from asks of the others.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use ide_factory::OrderId;
use ide_ui_common::workspace_host::Workspace;

use crate::model::draft::Draft;

/// The Leitstand's views together, as one of them reaches the others.
pub(crate) trait Views {
    /// The factory of `root` took a step, which every view of the folder shows.
    fn changed(&self, root: &Path);
    /// How many of the user's commands to the factory of each folder have no outcome yet.
    fn under_way(&self) -> &RefCell<HashMap<PathBuf, usize>>;
    /// Opens the Leitstand tab in `target`'s window, or brings it to the front; whether it shows.
    fn show_board(&self, target: &Target) -> bool;
    /// Opens the tab of the order `id` in `target`'s window, or brings it to the front; whether it shows.
    fn open_order(&self, target: &Target, id: &OrderId) -> bool;
    /// Opens the tab of the order `id` at its diff, for an order whose worktree no other view reaches.
    fn open_review(&self, target: &Target, id: &OrderId);
    /// Opens the tab of `draft` in `target`'s window, or brings it to the front; whether it shows.
    fn show_draft(&self, target: &Target, draft: Draft) -> bool;
    /// Shows "Software Factory für <Ordner>" on `target`'s window.
    fn show_project(self: Rc<Self>, target: &Target);
}

/// Where a command runs: the window, its folder and the Leitstand's views.
#[derive(Clone)]
pub(crate) struct Target {
    window: Workspace,
    root: PathBuf,
    views: Weak<dyn Views>,
}

impl Target {
    pub(crate) fn new(window: Workspace, root: PathBuf, views: Weak<dyn Views>) -> Target {
        Target { window, root, views }
    }

    pub(crate) fn window(&self) -> Workspace {
        self.window
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn views(&self) -> Option<Rc<dyn Views>> {
        self.views.upgrade()
    }

    /// Every view of the folder reads the factory again.
    pub(crate) fn refresh(&self) {
        if let Some(views) = self.views() {
            views.changed(&self.root);
        }
    }

    /// Whether a command to the folder's factory has no outcome yet.
    pub(crate) fn is_under_way(&self) -> bool {
        self.views()
            .is_some_and(|views| views.under_way().borrow().contains_key(&self.root))
    }

    /// Shows the Leitstand tab; whether it shows.
    pub(crate) fn show_board(&self) -> bool {
        self.views().is_some_and(|views| views.show_board(self))
    }

    /// Shows the tab of the order `id`; whether it shows.
    pub(crate) fn open_order(&self, id: &OrderId) -> bool {
        self.views().is_some_and(|views| views.open_order(self, id))
    }

    /// Shows the diff of the order `id` in its tab.
    pub(crate) fn open_review(&self, id: &OrderId) {
        if let Some(views) = self.views() {
            views.open_review(self, id);
        }
    }

    /// Shows the tab of `draft`; whether it shows.
    pub(crate) fn show_draft(&self, draft: Draft) -> bool {
        self.views().is_some_and(|views| views.show_draft(self, draft))
    }

    /// Shows the project dialog.
    pub(crate) fn show_project(&self) {
        if let Some(views) = self.views() {
            views.show_project(self);
        }
    }
}
