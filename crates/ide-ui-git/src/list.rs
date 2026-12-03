//! The Git list as its outline view sees it: an object for each row, the cells built for the rows, the rows below
//! each one, what the context menu acts on, and what a click, Return or opening a row does.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSMenu, NSView};
use objc2_foundation::{NSDateFormatter, NSNotification};

use super::model::{Read, RowKey, Section};
use super::panel::{GitPanel, key_of};
use ide_ui_common::panel::{KeptCells, RowItem, RowItems};
use ide_ui_common::util::ns;

#[derive(Default)]
pub(crate) struct List {
    /// The objects that stand for rows in the outline view, which keeps no reference of its own; the same object
    /// for a key for as long as the row exists, so the view keeps it open and selected.
    items: RowItems<RowKey>,
    /// The cells built for rows, kept while the rows show the same.
    cells: KeptCells<RowKey>,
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
    /// The rows below `item`, the sections for the top; `read` reads them from the state when they are not kept.
    pub(crate) fn children(
        &self,
        item: Option<&AnyObject>,
        read: impl FnOnce(Option<&RowKey>) -> Vec<RowKey>,
    ) -> Rc<[RowKey]> {
        let parent = match item {
            None => None,
            Some(item) => match key_of(item) {
                Some(key) => Some(key),
                None => return Rc::from([]),
            },
        };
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

    /// The object that stands for `key`, the same one for as long as its row exists.
    pub(crate) fn item(&self, mtm: MainThreadMarker, key: &RowKey) -> Retained<RowItem> {
        self.items.item(mtm, key)
    }

    /// The cell of `key`'s row, the one built before while the row shows the same.
    pub(crate) fn cell(&self, panel: &GitPanel, key: &RowKey) -> Option<Retained<NSView>> {
        let look = super::kept::look(&panel.read(), key);
        let Some(look) = look else {
            return super::rows::cell(panel, key);
        };
        self.cells.cell(key, &look, || super::rows::cell(panel, key))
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
        self.items.keep(|_| false);
        self.cells.keep(|_| false);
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
                // SAFETY: The item is one the data source hands to this view, kept alive by the panel.
                unsafe { outline.reloadItem(Some(&panel.item_for(&key))) };
            }
            return;
        }
        let selected = panel.selected_keys();
        self.cells.keep_shown();
        ide_ui_common::panel::reload(outline);
        let (sections, collapsed) = {
            let state = panel.read();
            (state.model.sections(), state.collapsed.clone())
        };
        for section in sections.into_iter().filter(|s| !collapsed.contains(s)) {
            let item = panel.item_for(&RowKey::Section(section));
            // SAFETY: The item is one the data source hands to this view, kept alive by the panel.
            unsafe { outline.expandItem(Some(&item)) };
        }
        #[cfg(feature = "worktrees")]
        let trees: Vec<_> = panel.read().open_trees.iter().cloned().map(RowKey::Worktree).collect();
        #[cfg(not(feature = "worktrees"))]
        let trees: Vec<RowKey> = Vec::new();
        let (commits, stashes): (Vec<_>, Vec<_>) = {
            let state = panel.read();
            let shown = |hash: &&ide_git::CommitId| state.model.commit(hash).is_some();
            let stashed = |hash: &&ide_git::CommitId| state.model.stash(hash).is_some();
            (
                state.open_commits.iter().filter(shown).cloned().collect(),
                state.open_stashes.iter().filter(stashed).cloned().collect(),
            )
        };
        let keys = trees
            .into_iter()
            .chain(commits.into_iter().map(RowKey::Commit))
            .chain(stashes.into_iter().map(RowKey::Stash));
        for key in keys {
            let item = panel.item_for(&key);
            // SAFETY: The item is one the data source hands to this view, kept alive by the panel.
            unsafe { outline.expandItem(Some(&item)) };
        }
        let rows = objc2_foundation::NSMutableIndexSet::new();
        for key in &selected {
            // SAFETY: The item is one the data source hands to this view, kept alive by the panel.
            let row = unsafe { outline.rowForItem(Some(&panel.item_for(key))) };
            if let Ok(row) = usize::try_from(row) {
                rows.addIndex(row);
            }
        }
        outline.selectRowIndexes_byExtendingSelection(&rows, false);
        let live = panel.read().all_keys();
        self.forget_gone(&live);
    }

    /// Lets go of the items and cells of rows the panel no longer has, after the outline view read the rows anew.
    fn forget_gone(&self, live: &HashSet<RowKey>) {
        self.items.keep(|key| live.contains(key));
        self.cells.keep(|key| live.contains(key));
    }

    /// A row opened or closed: the panel notes it, and reads the files of a commit or stash entry that opened.
    pub(crate) fn note_expansion(&self, panel: &GitPanel, notification: &NSNotification, expanded: bool) {
        let Some(info) = notification.userInfo() else { return };
        let Some(key) = info.objectForKey(&ns("NSObject")).and_then(|item| key_of(&item)) else {
            return;
        };
        let read = panel.state().expansion(key, expanded);
        match read {
            Some(Read::CommitChanges(hash)) => panel.history().read_changes(panel, &hash),
            Some(Read::StashChanges(hash)) => panel.stashes().read_changes(panel, &hash),
            None => {}
        }
    }

    /// The rows the open context menu acts on.
    pub(crate) fn menu_keys(&self) -> Vec<RowKey> {
        self.menu_keys.borrow().clone()
    }

    /// Makes `keys` the rows the context menu acts on.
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
        let outline = &ui.outline;
        let Some(item) = (row >= 0).then(|| outline.itemAtRow(row)).flatten() else {
            return;
        };
        let modifiers = objc2_app_kit::NSApplication::sharedApplication(panel.mtm())
            .currentEvent()
            .map(|event| event.modifierFlags());
        let extends = modifiers.is_some_and(|flags| {
            flags.intersects(objc2_app_kit::NSEventModifierFlags::Shift | objc2_app_kit::NSEventModifierFlags::Command)
        });
        if extends {
            return;
        }
        match key_of(&item) {
            Some(
                key @ (RowKey::File(..) | RowKey::WorktreeFile(..) | RowKey::CommitFile(..) | RowKey::StashFile(..)),
            ) => {
                panel.show_diff(&key, true);
            }
            Some(RowKey::Commit(_) | RowKey::Stash(_)) => outline.toggle(&item),
            Some(RowKey::More) => panel.history().read_more(panel),
            _ => {}
        }
    }

    /// Return or a double click: a file shows its diff, a section opens or closes.
    pub(crate) fn activate(&self, panel: &GitPanel, row: isize) {
        let Some(ui) = panel.ui() else { return };
        let outline = &ui.outline;
        let Some(item) = (row >= 0).then(|| outline.itemAtRow(row)).flatten() else {
            return;
        };
        match key_of(&item) {
            Some(key @ RowKey::File(Section::Conflicts, _)) => panel.open(vec![key]),
            Some(
                key @ (RowKey::File(..) | RowKey::WorktreeFile(..) | RowKey::CommitFile(..) | RowKey::StashFile(..)),
            ) => panel.show_diff(&key, false),
            Some(RowKey::Section(_) | RowKey::Worktree(_) | RowKey::Commit(_) | RowKey::Stash(_)) => {
                outline.toggle(&item)
            }
            Some(RowKey::More) => panel.history().read_more(panel),
            Some(RowKey::Rest(_)) | None => {}
        }
    }
}
