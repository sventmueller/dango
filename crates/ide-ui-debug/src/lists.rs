//! The rows of the panel's list and of the inspector's as AppKit asks for them again and again: the object that stands
//! for each, its cell, the rows below it and whether it opens. What a row *is* comes from the model alone, through the
//! functions below; [`Lists`] keeps the answers the same for as long as the model says the same.

use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

use ide_ui_common::panel::{KeyedTree, RowItem};
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSOutlineView, NSView};

use super::model::Model;
use super::model::rows::Key;
use super::model::variables::Row;

/// Which of the debugger's lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum List {
    /// Sessions, call stacks and breakpoints.
    Panel,
    /// Variables and watch expressions.
    Inspector,
}

/// What a row of the panel's list or of the inspector stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum RowKey {
    Panel(Key),
    Inspector(Row),
}

impl RowKey {
    pub(crate) fn list(&self) -> List {
        match self {
            RowKey::Panel(_) => List::Panel,
            RowKey::Inspector(_) => List::Inspector,
        }
    }

    /// Whether it heads a section, which is never selected.
    pub(crate) fn is_section(&self) -> bool {
        matches!(self, RowKey::Panel(Key::Section(_)) | RowKey::Inspector(Row::Part(_)))
    }

    /// Whether it can open in `model`.
    pub(crate) fn opens(&self, model: &Model) -> bool {
        match self {
            RowKey::Panel(key) => model.opens(key),
            RowKey::Inspector(row) => model.variables.opens(row),
        }
    }
}

/// The rows of `list` in `model` below `parent`, or the top ones.
fn below(model: &Model, list: List, parent: Option<&RowKey>) -> Vec<RowKey> {
    let panel = |key: Option<&Key>| model.rows(key).into_iter().map(RowKey::Panel).collect();
    let inspector = |row: Option<&Row>| model.variables.rows(row).into_iter().map(RowKey::Inspector).collect();
    match (list, parent) {
        (List::Panel, None) => panel(None),
        (List::Panel, Some(RowKey::Panel(key))) => panel(Some(key)),
        (List::Inspector, None) => inspector(None),
        (List::Inspector, Some(RowKey::Inspector(row))) => inspector(Some(row)),
        _ => Vec::new(),
    }
}

/// Every row either list has in `model`, opened or not.
fn live(model: &Model) -> HashSet<RowKey> {
    let mut live = HashSet::new();
    for list in [List::Panel, List::Inspector] {
        let mut keys = below(model, list, None);
        while let Some(key) = keys.pop() {
            keys.extend(below(model, list, Some(&key)));
            live.insert(key);
        }
    }
    live
}

/// What a row stands for, read in place.
pub(crate) fn row_key(item: &AnyObject) -> Option<&RowKey> {
    item.downcast_ref::<RowItem>()?.ivars().downcast_ref::<RowKey>()
}

/// The inspector row `item` stands for.
pub(crate) fn row_of(item: &AnyObject) -> Option<Row> {
    match row_key(item)? {
        RowKey::Inspector(row) => Some(row.clone()),
        RowKey::Panel(_) => None,
    }
}

/// A row of a list whose rows below are asked for, `None` for the top.
type Parent = (List, Option<RowKey>);

/// What both lists keep of their rows.
#[derive(Default)]
pub(crate) struct Lists {
    tree: KeyedTree<RowKey>,
    /// The rows below each row, or at the top, as the model has them now.
    children: RefCell<HashMap<Parent, Rc<[RowKey]>>>,
    /// Whether each row could open when its list last asked.
    openable: RefCell<HashMap<RowKey, bool>>,
}

impl Lists {
    pub(crate) fn tree(&self) -> &KeyedTree<RowKey> {
        &self.tree
    }

    /// The model may change now: the lists ask for their rows anew.
    pub(crate) fn model_changes(&self) {
        self.children.borrow_mut().clear();
    }

    /// The rows of `list` below `parent`, worked out once per change of the model that `read` gives.
    pub(crate) fn below<'a>(
        &self,
        list: List,
        parent: Option<&AnyObject>,
        read: impl FnOnce() -> Ref<'a, Model>,
    ) -> Rc<[RowKey]> {
        let parent = match parent.map(row_key) {
            None => None,
            Some(Some(key)) if key.list() == list => Some(key.clone()),
            Some(_) => return Rc::from([]),
        };
        let asked = (list, parent);
        if let Some(keys) = self.children.borrow().get(&asked) {
            return keys.clone();
        }
        let keys: Rc<[RowKey]> = below(&read(), list, asked.1.as_ref()).into();
        self.children.borrow_mut().insert(asked, keys.clone());
        keys
    }

    /// The cell of `key`, built only when it shows something else than `shown` so far.
    pub(crate) fn cell(
        &self,
        key: &RowKey,
        shown: &impl Hash,
        build: impl FnOnce() -> Retained<NSView>,
    ) -> Option<Retained<NSView>> {
        self.tree.cell(key, shown, || Some(build()))
    }

    /// AppKit asked whether `item` can open and heard `opens`.
    pub(crate) fn told_openable(&self, item: &AnyObject, opens: bool) {
        let Some(key) = row_key(item) else { return };
        let mut openable = self.openable.borrow_mut();
        if openable.get(key) != Some(&opens) {
            openable.insert(key.clone(), opens);
        }
    }

    /// Whether `item` can open now, as `opens` says, where it could not when AppKit asked, or the other way round.
    fn openable_changed(&self, item: &AnyObject, opens: bool) -> bool {
        let told = row_key(item).and_then(|key| self.openable.borrow().get(key).copied());
        told.is_some_and(|told| told != opens)
    }

    /// Reloads `view`, in place while it shows the same rows, keeps the rows the user opened, opens those `open` names
    /// and keeps the selection; `opens` says whether the row of an item can open now.
    pub(crate) fn reload(&self, view: &NSOutlineView, open: &[RowKey], opens: impl Fn(&AnyObject) -> bool) {
        let _arranging = self.tree.arrange();
        let selected: Option<RowKey> = KeyedTree::key_at(view, view.selectedRow());
        // A row reloaded in place keeps its chevron, which only a row view new to the list places.
        let changed = (0..view.numberOfRows())
            .filter_map(|row| view.itemAtRow(row))
            .any(|item| self.openable_changed(&item, opens(&item)));
        if changed {
            view.reloadData();
        } else {
            ide_ui_common::panel::reload(view);
        }
        for key in open {
            self.tree.set_open(view, key, true);
        }
        if let Some(key) = selected.filter(|key| self.tree.row_of(view, key).is_some()) {
            self.tree.select(view, &[key]);
        }
    }

    /// Selects the row of `key` in `view` and brings it into view, which is not the user's choice.
    pub(crate) fn show(&self, view: &NSOutlineView, key: RowKey) {
        if let Some(row) = self.tree.row_of(view, &key) {
            let _arranging = self.tree.arrange();
            self.tree.select(view, &[key]);
            view.scrollRowToVisible(row.cast_signed());
        }
    }

    /// Lets go of the rows `model` no longer has, after both lists read their rows anew.
    pub(crate) fn forget_gone(&self, model: &Model) {
        let live = live(model);
        self.tree.keep(|key| live.contains(key));
        self.openable.borrow_mut().retain(|key, _| live.contains(key));
    }
}

#[cfg(test)]
mod tests {
    use ide_dap::persisted::Debugging;

    use super::*;
    use crate::model::session::{Frame, Origin, Session, Thread};
    use crate::model::variables::Part;

    fn stopped() -> Model {
        let mut model = Model::new(Debugging::default());
        let mut session = Session::new(1, "app", Origin::Launched);
        session.threads = vec![Thread {
            id: 7,
            name: "main".into(),
            frames: Some(vec![Frame {
                id: 10,
                name: "main".into(),
                path: None,
                line: 0,
                column: 0,
            }]),
        }];
        model.sessions.push(session);
        model
    }

    #[test]
    fn each_list_has_its_own_rows_and_none_below_a_row_of_the_other() {
        let model = stopped();
        let top = |list| below(&model, list, None);
        assert!(top(List::Panel).iter().all(|key| key.list() == List::Panel));
        assert!(top(List::Inspector).iter().all(|key| key.list() == List::Inspector));
        let part = RowKey::Inspector(Row::Part(Part::Watches));
        assert!(below(&model, List::Panel, Some(&part)).is_empty());
        assert!(!below(&model, List::Inspector, Some(&part)).is_empty());
    }

    #[test]
    fn a_row_deep_below_lives_until_the_model_drops_it() {
        let mut model = stopped();
        let frame = RowKey::Panel(Key::Frame(1, 7, 0));
        assert!(live(&model).contains(&frame));
        model.sessions.clear();
        assert!(!live(&model).contains(&frame));
    }
}
