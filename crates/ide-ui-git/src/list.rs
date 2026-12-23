//! The Git list as its outline view sees it: an object for each row, the cells built for the rows, the rows below
//! each one, what the context menu acts on, and what a click, Return or opening a row does.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSMenu, NSView};
use objc2_foundation::{NSDateFormatter, NSNotification};

use super::model::{Read, RowKey};
use super::panel::GitPanel;
use ide_ui_common::panel::KeyedTree;
use model::RowAction;

#[derive(Default)]
pub(crate) struct List {
    tree: KeyedTree<RowKey>,
    /// Writes the times of commits in their tooltips.
    dates: OnceCell<Retained<NSDateFormatter>>,
    /// The keys below each row the outline asked for, kept until the state changes.
    children: RefCell<HashMap<Option<RowKey>, Rc<[RowKey]>>>,
    /// The state changed while the page was out of view, so the list reloads when it comes into view.
    stale: Cell<bool>,
    /// The rows the open context menu acts on.
    menu_keys: RefCell<Vec<RowKey>>,
}

impl List {
    pub(crate) fn tree(&self) -> &KeyedTree<RowKey> {
        &self.tree
    }

    /// The rows below `parent`, the sections for the top; `read` reads them from the state when they are not kept.
    pub(crate) fn children(
        &self,
        parent: Option<&RowKey>,
        read: impl FnOnce(Option<&RowKey>) -> Vec<RowKey>,
    ) -> Rc<[RowKey]> {
        let parent = parent.cloned();
        if let Some(found) = self.children.borrow().get(&parent) {
            return found.clone();
        }
        let found: Rc<[RowKey]> = read(parent.as_ref()).into();
        self.children.borrow_mut().insert(parent, found.clone());
        found
    }

    /// Forgets the rows below each row, as the state is about to change.
    pub(crate) fn invalidate(&self) {
        self.children.borrow_mut().clear();
    }

    /// The cell of `key`'s row, the one built before while the row shows the same.
    pub(crate) fn cell(&self, panel: &GitPanel, key: &RowKey) -> Option<Retained<NSView>> {
        let look = super::kept::look(&panel.read(), key);
        let Some(look) = look else {
            return super::rows::cell(panel, key);
        };
        self.tree.cell(key, &look, || super::rows::cell(panel, key))
    }

    /// The formatter of the day and time in the user's format.
    pub(crate) fn dates(&self) -> &NSDateFormatter {
        self.dates.get_or_init(|| {
            let formatter = NSDateFormatter::new();
            formatter.setDateStyle(objc2_foundation::NSDateFormatterStyle::LongStyle);
            formatter.setTimeStyle(objc2_foundation::NSDateFormatterStyle::ShortStyle);
            formatter
        })
    }

    /// Lets go of the rows' objects and cells along with the views.
    pub(crate) fn release(&self) {
        self.tree.keep(|_| false);
        self.children.borrow_mut().clear();
        self.stale.set(false);
    }

    /// Reloads the list if the state changed while the page was out of view.
    pub(crate) fn catch_up(&self, panel: &GitPanel) {
        if self.stale.get() {
            self.reload(panel);
        }
    }

    /// Reloads the list, keeping which sections are closed and which rows are selected; only the rows that changed,
    /// when the last refresh changed nothing else.
    pub(crate) fn reload(&self, panel: &GitPanel) {
        let only = panel.state().reload_only.take();
        let away = panel.out_of_view();
        self.stale.set(away);
        if away {
            return;
        }
        let Some(ui) = panel.ui() else { return };
        let outline = &ui.outline;
        if let Some(keys) = only {
            for key in keys {
                self.tree.reload_row(outline, &key);
            }
            return;
        }
        let selected = KeyedTree::selected(outline);
        self.tree.reload(outline);
        self.tree.unfold(
            outline,
            None,
            |parent| panel.children(parent),
            |key, _| panel.read().open.fold(key),
        );
        self.tree.select(outline, &selected);
        let live = panel.read().all_keys();
        self.tree.keep(|key| live.contains(key));
    }

    /// The rows below the row of `key` were read: shows them where the list has that row, which opens if it should.
    pub(crate) fn show_below(&self, panel: &GitPanel, key: &RowKey) {
        let Some(ui) = panel.ui() else { return };
        let outline = &ui.outline;
        if self.tree.row_of(outline, key).is_none() {
            return;
        }
        self.tree.reload_below(outline, key);
        if panel.read().open.is_open(key) {
            self.tree.set_open(outline, key, true);
        }
    }

    /// A row opened or closed, by the user or the list itself: the panel notes it, and reads the files of a commit or stash entry that opened.
    pub(crate) fn note_expansion(&self, panel: &GitPanel, notification: &NSNotification, expanded: bool) {
        let Some(toggled) = self.tree.toggled(notification, expanded) else {
            return;
        };
        let read = panel.state().open.note(toggled.key, expanded);
        match read {
            Some(Read::CommitChanges(hash)) => panel.history().read_changes(panel, &hash),
            Some(Read::StashChanges(hash)) => panel.stashes().read_changes(panel, &hash),
            None => {}
        }
    }

    pub(crate) fn menu_keys(&self) -> Vec<RowKey> {
        self.menu_keys.borrow().clone()
    }

    pub(crate) fn set_menu_keys(&self, keys: Vec<RowKey>) {
        *self.menu_keys.borrow_mut() = keys;
    }

    /// What a click, the context menu or a key acts on: the clicked row, and the whole selection when it includes it.
    pub(crate) fn keys_for(&self, panel: &GitPanel, sender: Option<&AnyObject>) -> Vec<RowKey> {
        if sender.is_some_and(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>().is_some()) {
            return self.menu_keys();
        }
        let Some(ui) = panel.ui() else { return Vec::new() };
        let outline = &ui.outline;
        let row = sender
            .and_then(|s| s.downcast_ref::<NSView>())
            .map_or(-1, |view| outline.rowForView(view));
        outline.keys_around(row)
    }

    /// The context menu for the clicked row, or the selection it belongs to.
    pub(crate) fn fill_menu(&self, panel: &GitPanel, menu: &NSMenu) {
        menu.removeAllItems();
        menu.setAutoenablesItems(false);
        let Some(ui) = panel.ui() else { return };
        let keys = ui.outline.keys_around(ui.outline.clickedRow());
        let entries = super::rows::menu_entries(&keys, &panel.read().model);
        self.set_menu_keys(keys);
        let mtm = panel.mtm();
        for (title, action) in entries {
            let Some(action) = action else {
                menu.addItem(&ide_ui_common::util::separator(mtm));
                continue;
            };
            let entry = ide_ui_common::util::item(mtm, title, Some(action), "");
            ide_ui_common::util::set_target(&entry, panel);
            menu.addItem(&entry);
        }
    }

    /// A single click: a file shows its diff in the preview tab, unless the click adds to the selection.
    pub(crate) fn preview(&self, panel: &GitPanel, row: isize) {
        let Some(ui) = panel.ui() else { return };
        let Some(key) = KeyedTree::key_at(&ui.outline, row) else {
            return;
        };
        let modifiers = objc2_app_kit::NSApplication::sharedApplication(panel.mtm())
            .currentEvent()
            .map(|event| event.modifierFlags());
        let extends = modifiers.is_some_and(|flags| {
            flags.intersects(objc2_app_kit::NSEventModifierFlags::Shift | objc2_app_kit::NSEventModifierFlags::Command)
        });
        act(panel, row, &key, model::click(&key, extends));
    }

    /// Return or a double click: a file shows its diff, a section opens or closes.
    pub(crate) fn activate(&self, panel: &GitPanel, row: isize) {
        let Some(ui) = panel.ui() else { return };
        if let Some(key) = KeyedTree::key_at(&ui.outline, row) {
            act(panel, row, &key, model::activate(&key));
        }
    }
}

/// Does `action` for the row of `key` at `row`.
fn act(panel: &GitPanel, row: isize, key: &RowKey, action: RowAction) {
    match action {
        RowAction::Diff { preview } => super::ops::show_diff(panel, key, preview),
        RowAction::Open => super::ops::open(panel, vec![key.clone()]),
        RowAction::Toggle => {
            if let Some(ui) = panel.ui() {
                KeyedTree::<RowKey>::toggle(&ui.outline, row);
            }
        }
        RowAction::ReadMore => panel.history().read_more(panel),
        RowAction::Nothing => {}
    }
}

mod model;
