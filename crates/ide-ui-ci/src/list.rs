//! The CI panel's list: its rows as the state has them, reloaded only when they changed and only in view, with the
//! times in their cells kept current.

use std::cell::Cell;

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use super::clock::Clock;
use super::model::Key;
use super::panel::CiPanel;
use super::rows::{self, rules};
use ide_ui_common::panel::{Fold, HeldReload, KeyedTree, TreeOwner};
use ide_ui_common::source::OutlineRows;

#[derive(Default)]
pub(crate) struct RunList {
    tree: KeyedTree<Key>,
    held: HeldReload,
    /// The revision of the rows the list last reloaded with.
    shown_revision: Cell<Option<u64>>,
    clock: Clock,
}

impl RunList {
    pub(crate) fn clock(&self) -> &Clock {
        &self.clock
    }

    /// Brings the list in line with what was read: only the times while the rows are the ones it shows.
    pub(crate) fn show(&self, panel: &CiPanel) {
        if self.shown_revision.get() == Some(panel.read().revision()) {
            panel.ui().show_empty_list(panel);
            self.clock.retime_shown(panel);
        } else {
            self.reload(panel);
        }
        self.clock.start(panel);
    }

    /// The page came into view: the list catches up with what changed while it was away.
    pub(crate) fn came_into_view(&self, panel: &CiPanel) {
        if self.held.catch_up(&panel.ui().page) {
            self.reload(panel);
        }
        self.clock.retime_shown(panel);
        self.clock.start(panel);
    }

    /// Reloads the list, keeping the selection and what the user opened or closed; out of view it waits.
    fn reload(&self, panel: &CiPanel) {
        if self.held.holds(&panel.ui().page) {
            return;
        }
        let outline = &panel.ui().outline;
        let selected = KeyedTree::selected(outline);
        self.shown_revision.set(Some(panel.read().revision()));
        self.clock.forget();
        self.tree.reload(outline);
        panel.unfold(outline, None);
        self.tree.select(outline, &selected);
        panel.ui().show_empty_list(panel);
    }

    /// The cell of `key`'s row, the one built before while the row shows the same, with its times brought up to now.
    fn cell(&self, panel: &CiPanel, key: &Key) -> Option<Retained<NSView>> {
        let look = rules::look(&panel.read(), key)?;
        let mut built = false;
        let cell = self.tree.cell(key, &look, || {
            built = true;
            let texts = rows::texts(&panel.read(), key)?;
            Some(rows::styled_cell(panel.mtm(), &texts))
        })?;
        if built {
            self.clock.note(*key);
        } else if self.clock.is_stale(key) {
            self.clock.retime(panel, key, &cell);
        }
        Some(cell)
    }
}

impl TreeOwner for CiPanel {
    type Key = Key;

    fn tree(&self) -> &KeyedTree<Key> {
        &self.list().tree
    }

    /// Runs at the top, then GitLab's stages, then jobs, then steps; or the open merge requests or issues.
    fn with_children<R>(&self, parent: Option<&Key>, read: impl FnOnce(&[Key]) -> R) -> R {
        read(self.read().children(parent.copied()))
    }

    fn cell(&self, key: &Key) -> Option<Retained<NSView>> {
        self.list().cell(self, key)
    }

    fn fold(&self, key: &Key, place: usize) -> Fold {
        if rules::stands_open(&self.read(), key, place) {
            Fold::Open
        } else {
            Fold::Closed
        }
    }

    /// A row stays as the user leaves it; what it shows opens as its states ask for.
    fn user_toggled(&self, key: Key, open: bool) {
        self.state().chosen.insert(key, open);
        if open {
            self.unfold(&self.ui().outline, Some(&key));
        }
    }
}

/// The rows of the panel's outline, each as tall as its kind.
pub(crate) fn ci_rows() -> OutlineRows<CiPanel> {
    ide_ui_common::panel::tree_rows::<CiPanel>()
        .heights(|_, _, item| rows::height(KeyedTree::<Key>::key_of(item).as_ref()))
}
