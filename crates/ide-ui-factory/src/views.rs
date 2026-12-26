//! What the views of a folder show together after its factory took a step, and how one of them reaches the others.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_factory::OrderId;

use crate::host::host;
use crate::model::draft::Draft;
use crate::state::State;
use crate::target::{Target, Views};
use crate::{draft, tabs};

impl Views for State {
    fn changed(&self, root: &Path) {
        changed(self, root);
    }

    fn under_way(&self) -> &RefCell<HashMap<PathBuf, usize>> {
        &self.under_way
    }

    fn show_board(&self, target: &Target) -> bool {
        tabs::show_board(self, target)
    }

    fn open_order(&self, target: &Target, id: &OrderId) -> bool {
        tabs::open_order(self, target, id)
    }

    fn open_review(&self, target: &Target, id: &OrderId) {
        tabs::open_review(self, target, id);
    }

    fn show_draft(&self, target: &Target, draft: Draft) -> bool {
        tabs::show_draft(self, target, draft)
    }

    fn show_project(self: Rc<Self>, target: &Target) {
        tabs::show_project(&Rc::downgrade(&self), target);
    }
}

/// The factory of `root` took a step: every panel and tab of the folder shows it.
pub(crate) fn changed(state: &State, root: &Path) {
    let panel = state.panels.for_root(root).into_iter().next();
    if let Some(panel) = panel.filter(|_| host().factory(root).loaded()) {
        let here: Vec<String> = {
            let mut drafts = state.waiting_drafts.borrow_mut();
            let (here, rest): (Vec<_>, Vec<_>) = drafts.drain(..).partition(|(folder, _)| folder == root);
            *drafts = rest;
            here.into_iter().map(|(_, id)| id).collect()
        };
        for id in here {
            // The factory may have read its folder before the app has its drafts, so one not found yet waits on.
            if !draft::open(&panel.target(), &id) {
                state.waiting_drafts.borrow_mut().push((root.to_path_buf(), id));
            }
        }
    }
    for panel in state.panels.for_root(root) {
        panel.reload();
    }
    for tab in state.boards.live().into_iter().filter(|tab| tab.root() == root) {
        tab.reload();
    }
    for tab in state.orders_of(root) {
        tab.reload();
    }
    for tab in state.drafts.live().into_iter().filter(|tab| tab.root() == root) {
        // A folder its factory has not loaded says nothing of its drafts, which older servers answer as none.
        if host().factory(root).loaded() {
            tab.take_outside_change();
        }
        tab.show_state();
    }
}

/// The draft `draft` of `root` started as the order its `outcome` names, or the words of what kept it back: its tab
/// gives way to the order's or says why.
pub(crate) fn draft_started(state: &State, root: &Path, draft: &str, outcome: Result<OrderId, Vec<String>>) {
    let tab = state
        .drafts
        .live()
        .into_iter()
        .find(|tab| tab.root() == root && tab.id() == draft);
    match tab {
        Some(tab) => tab.started(outcome),
        None => changed(state, root),
    }
}
