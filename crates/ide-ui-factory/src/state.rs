//! What the crate keeps for every window: its panels, tabs and dialogs, and what it last told the user.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_ui_common::registry::Registry;
use ide_ui_common::workspace_host::Workspace;
use objc2::rc::{Retained, Weak};
use objc2::runtime::NSObject;

use crate::board::BoardTab;
use crate::draft::DraftTab;
use crate::model::notices::Notices;
use crate::order::OrderTab;
use crate::panel::FactoryPanel;
use crate::project::ProjectSheet;

/// The Leitstand's panels, tabs and menu target of every window, and what it last told the user per folder.
#[derive(Default)]
pub struct State {
    pub(crate) panels: Registry<Retained<FactoryPanel>>,
    pub(crate) boards: Registry<Weak<BoardTab>>,
    pub(crate) orders: Registry<Weak<OrderTab>>,
    pub(crate) drafts: Registry<Weak<DraftTab>>,
    pub(crate) projects: Registry<Weak<ProjectSheet>>,
    pub(crate) commands: OnceCell<Retained<NSObject>>,
    pub(crate) notices: RefCell<HashMap<PathBuf, Notices>>,
    /// The drafts, by folder, whose tabs came back with a window's layout before the folder's drafts were read (E64,
    /// E219).
    pub(crate) waiting_drafts: RefCell<Vec<(PathBuf, String)>>,
    /// How many of the user's commands to the factory of each folder have no outcome yet, which the views show.
    pub(crate) under_way: RefCell<HashMap<PathBuf, usize>>,
}

impl State {
    /// A tab of `window` may have come to the front: the Leitstand and order tabs that missed a change out of view and
    /// show now catch up on it.
    pub(crate) fn came_to_front(&self, window: Workspace) {
        for tab in self.boards.live().into_iter().filter(|tab| tab.window() == window) {
            tab.catch_up();
        }
        for tab in self.orders.live().into_iter().filter(|tab| tab.window() == window) {
            tab.catch_up();
        }
    }

    /// The order tabs of the folder `root`.
    pub(crate) fn orders_of(&self, root: &Path) -> Vec<Retained<OrderTab>> {
        self.orders
            .live()
            .into_iter()
            .filter(|tab| tab.root() == root)
            .collect()
    }
}
