//! The rows of one of the debugger's lists as AppKit asks for them again and again: the object that stands for each, its
//! cell, the rows below it and whether it opens, kept the same for as long as the model says the same.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use ide_ui_common::panel::{Fold, KeyedTree, TreeOwner, tree_rows};
use ide_ui_common::source::OutlineRows;
use ide_ui_common::ui_size;
use objc2::rc::{Retained, Weak};
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSOutlineView, NSView};
use objc2_foundation::NSObjectProtocol;

use super::DebugPanel;
use crate::lists::{LINE_HEIGHT, List, RowKey, below, live};
use crate::model::Model;

pub(crate) struct ListIvars {
    list: List,
    panel: Weak<DebugPanel>,
    tree: KeyedTree<RowKey>,
    /// The rows below each row, or at the top, as the model has them now.
    children: RefCell<HashMap<Option<RowKey>, Rc<[RowKey]>>>,
    /// Whether each row could open when AppKit last asked.
    openable: RefCell<HashMap<RowKey, bool>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `DebugList` does not implement Drop.
    /// What the outline view of the panel, or of the inspector, shows of the debugger it belongs to.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEDebugList"]
    #[ivars = ListIvars]
    pub(crate) struct DebugList;

    unsafe impl NSObjectProtocol for DebugList {}
);

/// What the panel's list and the inspector's show.
pub(crate) struct Lists {
    pub(crate) panel: Retained<DebugList>,
    pub(crate) inspector: Retained<DebugList>,
}

impl Lists {
    pub(crate) fn both(&self) -> [&DebugList; 2] {
        [&self.panel, &self.inspector]
    }
}

impl DebugList {
    pub(crate) fn new(mtm: MainThreadMarker, panel: &DebugPanel, list: List) -> Retained<DebugList> {
        let this = DebugList::alloc(mtm).set_ivars(ListIvars {
            list,
            panel: Weak::new(panel),
            tree: KeyedTree::default(),
            children: RefCell::default(),
            openable: RefCell::default(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn panel(&self) -> Option<Retained<DebugPanel>> {
        self.ivars().panel.load()
    }

    /// The model may change now: AppKit gets its rows worked out anew.
    pub(crate) fn model_changes(&self) {
        self.ivars().children.borrow_mut().clear();
    }

    /// The rows below `parent`, worked out once per change of the model.
    fn below(&self, parent: Option<&RowKey>) -> Rc<[RowKey]> {
        let parent = parent.cloned();
        if let Some(keys) = self.ivars().children.borrow().get(&parent) {
            return keys.clone();
        }
        let Some(panel) = self.panel() else {
            return Rc::from([]);
        };
        let keys: Rc<[RowKey]> = below(&panel.read(), self.ivars().list, parent.as_ref()).into();
        self.ivars().children.borrow_mut().insert(parent, keys.clone());
        keys
    }

    fn opens(&self, key: &RowKey) -> bool {
        key.list() == self.ivars().list && self.panel().is_some_and(|panel| key.opens(&panel.read()))
    }

    /// Whether the row of `key` can open now where it could not when AppKit asked, or the other way round.
    fn openable_changed(&self, key: &RowKey) -> bool {
        let told = self.ivars().openable.borrow().get(key).copied();
        told.is_some_and(|told| told != self.opens(key))
    }

    /// Reloads `view`, in place while it shows the same rows, keeps the rows the user opened, opens those `open` names
    /// and keeps the selection.
    pub(crate) fn reload(&self, view: &NSOutlineView, open: &[RowKey]) {
        let tree = self.tree();
        let _arranging = tree.arrange();
        let selected = KeyedTree::key_at(view, view.selectedRow());
        // A row reloaded in place keeps its chevron, which only a row view new to the list places.
        let changed = (0..view.numberOfRows())
            .filter_map(|row| KeyedTree::key_at(view, row))
            .any(|key| self.openable_changed(&key));
        if changed {
            view.reloadData();
        } else {
            ide_ui_common::panel::reload(view);
        }
        for key in open {
            tree.set_open(view, key, true);
        }
        if let Some(key) = selected.filter(|key| tree.row_of(view, key).is_some()) {
            tree.select(view, &[key]);
        }
    }

    /// Selects the row of `key` in `view` and brings it into view, which is not the user's choice.
    pub(crate) fn show(&self, view: &NSOutlineView, key: RowKey) {
        let tree = self.tree();
        if let Some(row) = tree.row_of(view, &key) {
            let _arranging = tree.arrange();
            tree.select(view, &[key]);
            view.scrollRowToVisible(row.cast_signed());
        }
    }

    /// Lets go of the rows `model` no longer has, after the list read its rows anew.
    pub(crate) fn forget_gone(&self, model: &Model) {
        let live = live(model, self.ivars().list);
        self.tree().keep(|key| live.contains(key));
        self.ivars().openable.borrow_mut().retain(|key, _| live.contains(key));
    }
}

impl TreeOwner for DebugList {
    type Key = RowKey;

    fn tree(&self) -> &KeyedTree<RowKey> {
        &self.ivars().tree
    }

    fn with_children<R>(&self, parent: Option<&RowKey>, read: impl FnOnce(&[RowKey]) -> R) -> R {
        read(&self.below(parent))
    }

    fn cell(&self, key: &RowKey) -> Option<Retained<NSView>> {
        self.panel()?.row_view(self.tree(), key)
    }

    /// The rows below a variable are asked of the program only once it opens. What AppKit hears here is kept for
    /// [`DebugList::reload`].
    fn expandable(&self, key: &RowKey) -> bool {
        let opens = self.opens(key);
        let mut openable = self.ivars().openable.borrow_mut();
        if openable.get(key) != Some(&opens) {
            openable.insert(key.clone(), opens);
        }
        opens
    }

    fn fold(&self, _key: &RowKey, _place: usize) -> Fold {
        Fold::Kept
    }

    fn user_toggled(&self, key: RowKey, open: bool) {
        if let Some(panel) = self.panel() {
            panel.row_toggled(key, open);
        }
    }
}

/// What the outline view of a list shows of it.
pub(crate) fn rows() -> OutlineRows<DebugList> {
    let key = KeyedTree::<RowKey>::key_of;
    tree_rows::<DebugList>()
        .heights(move |_, _, item| ui_size::scaled(key(item).map_or(LINE_HEIGHT, |key| key.height())))
        .selectable(move |_, _, item| key(item).is_some_and(|key| !key.is_section()))
        .on_selection(|list| {
            if list.ivars().list == List::Panel
                && !list.tree().is_arranging()
                && let Some(panel) = list.panel()
            {
                panel.row_selected();
            }
        })
}
