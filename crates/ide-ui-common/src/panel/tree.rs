//! What every outline view of keyed rows does alike: the object and the cell that stand for each row, which rows
//! stand open after a reload, telling the user's opening of a row from the panel's own, and keeping the selection.
//! Which rows there are, what they show and which of them open stays with the owner, a [`TreeOwner`].

use std::cell::Cell;
use std::hash::Hash;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSOutlineView, NSTableViewAnimationOptions, NSView};
use objc2_foundation::{NSMutableIndexSet, NSNotification};

use super::{KeptCells, RowItem, RowItems};
use crate::source::OutlineRows;
use crate::util::{FlagGuard, ns};

/// How a row should stand once its list read its rows anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    /// Open, and the rows below it as they want to stand.
    Open,
    /// Closed, whatever is below it.
    Closed,
    /// As the outline has it, but the rows below it as they want to stand.
    Kept,
    /// As the outline has it, and all below it too.
    Leaf,
}

/// Goes through the rows below `parent`, a row before the ones below it, and hands `act` each one to open, `true`, or
/// to close, `false`; `fold` says how a row stands from its key and its place among its siblings.
fn arrange<K, C: AsRef<[K]>>(
    parent: Option<&K>,
    children: &impl Fn(Option<&K>) -> C,
    fold: &impl Fn(&K, usize) -> Fold,
    act: &impl Fn(&K, bool),
) {
    for (place, key) in children(parent).as_ref().iter().enumerate() {
        match fold(key, place) {
            Fold::Open => act(key, true),
            Fold::Closed => {
                act(key, false);
                continue;
            }
            Fold::Kept => {}
            Fold::Leaf => continue,
        }
        arrange(Some(key), children, fold, act);
    }
}

/// A row that opened or closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toggled<K> {
    pub key: K,
    pub open: bool,
    /// Whether the user did it, not the tree itself.
    pub by_user: bool,
}

/// The rows of one outline view by their keys: the objects and cells that stand for them, and whether the tree itself
/// opens, closes or selects rows right now.
pub struct KeyedTree<K> {
    items: RowItems<K>,
    cells: KeptCells<K>,
    arranging: Cell<bool>,
}

impl<K> Default for KeyedTree<K> {
    fn default() -> Self {
        KeyedTree {
            items: RowItems::default(),
            cells: KeptCells::default(),
            arranging: Cell::new(false),
        }
    }
}

impl<K: Clone + Eq + Hash + 'static> KeyedTree<K> {
    /// The object that stands for `key`, the same one for as long as the tree keeps the key.
    pub fn item(&self, mtm: MainThreadMarker, key: &K) -> Retained<RowItem> {
        self.items.item(mtm, key)
    }

    pub fn key_of(item: &AnyObject) -> Option<K> {
        RowItems::<K>::key_of(item)
    }

    /// The cell of `key`'s row, the one built before while the row shows the same `look`.
    pub fn cell(
        &self,
        key: &K,
        look: &impl Hash,
        build: impl FnOnce() -> Option<Retained<NSView>>,
    ) -> Option<Retained<NSView>> {
        self.cells.cell(key, look, build)
    }

    /// Lets go of the objects and cells of rows `live` no longer knows, once the outline view read its rows anew.
    pub fn keep(&self, mut live: impl FnMut(&K) -> bool) {
        self.items.keep(&mut live);
        self.cells.keep(live);
    }

    /// Lets go of the cells far out of view, before a reload.
    pub fn drop_hidden_cells(&self) {
        self.cells.keep_shown();
    }

    /// Reads the rows of `outline` anew, in place where it still shows the same ones.
    pub fn reload(&self, outline: &NSOutlineView) {
        self.drop_hidden_cells();
        super::reload(outline);
    }

    pub fn reload_row(&self, outline: &NSOutlineView, key: &K) {
        if let Some(item) = self.items.get(key) {
            // SAFETY: The item is the one the data source hands to this view for the key.
            unsafe { outline.reloadItem(Some(&item)) };
        }
    }

    /// Reads the row of `key` and the ones below it anew.
    pub fn reload_below(&self, outline: &NSOutlineView, key: &K) {
        if let Some(item) = self.items.get(key) {
            // SAFETY: The item is the one the data source hands to this view for the key.
            unsafe { outline.reloadItem_reloadChildren(Some(&item), true) };
        }
    }

    /// Opens and closes the rows of `outline` below `parent`, or all of them, as `fold` says from each row's key and
    /// its place among its siblings. No borrow the outline's callbacks need may be held.
    pub fn unfold<C: AsRef<[K]>>(
        &self,
        outline: &NSOutlineView,
        parent: Option<&K>,
        children: impl Fn(Option<&K>) -> C,
        fold: impl Fn(&K, usize) -> Fold,
    ) {
        arrange(parent, &children, &fold, &|key, open| self.set_open(outline, key, open));
    }

    /// Opens or closes the row of `key`, which does not count as the user's doing.
    pub fn set_open(&self, outline: &NSOutlineView, key: &K, open: bool) {
        let item = self.item(outline.mtm(), key);
        let _arranging = self.arrange();
        // SAFETY: The item is the one the data source hands to this view for the key.
        unsafe {
            if outline.isItemExpanded(Some(&item)) == open {
                return;
            }
            if open {
                outline.expandItem(Some(&item));
            } else {
                outline.collapseItem(Some(&item));
            }
        }
    }

    /// Whether the row of `key` stands open in `outline`.
    pub fn is_open(&self, outline: &NSOutlineView, key: &K) -> bool {
        self.items.get(key).is_some_and(|item| {
            // SAFETY: The item is the one the data source hands to this view for the key.
            unsafe { outline.isItemExpanded(Some(&item)) }
        })
    }

    /// Takes the rows at the places `removed` below `parent`, or the top ones for none, out of `outline`, then puts in
    /// those that are at the places `inserted` now; the others stay as they stand.
    pub fn move_rows(&self, outline: &NSOutlineView, parent: Option<&K>, removed: &[usize], inserted: &[usize]) {
        let item = match parent.map(|key| self.items.get(key)) {
            None => None,
            Some(Some(item)) => Some(item),
            Some(None) => return,
        };
        let item: Option<&AnyObject> = item.as_deref().map(AsRef::as_ref);
        let places = |rows: &[usize]| {
            let set = NSMutableIndexSet::new();
            for row in rows {
                set.addIndex(*row);
            }
            set
        };
        let none = NSTableViewAnimationOptions::empty();
        outline.beginUpdates();
        // SAFETY: The parent is nil for the top level or the item the data source handed to this view, and the caller
        // gives the places of rows it showed before and shows now.
        unsafe {
            if !removed.is_empty() {
                outline.removeItemsAtIndexes_inParent_withAnimation(&places(removed), item, none);
            }
            if !inserted.is_empty() {
                outline.insertItemsAtIndexes_inParent_withAnimation(&places(inserted), item, none);
            }
        }
        outline.endUpdates();
    }

    /// What the tree does to its outline view until the guard drops does not count as the user's doing.
    pub fn arrange(&self) -> FlagGuard<'_> {
        FlagGuard::raise(&self.arranging)
    }

    /// Whether what the outline view reports now is the tree's own doing.
    pub fn is_arranging(&self) -> bool {
        self.arranging.get()
    }

    /// The row that AppKit's `notification` says opened or closed.
    pub fn toggled(&self, notification: &NSNotification, open: bool) -> Option<Toggled<K>> {
        let item = notification.userInfo()?.objectForKey(&ns("NSObject"))?;
        Some(Toggled {
            key: Self::key_of(&item)?,
            open,
            by_user: !self.is_arranging(),
        })
    }

    pub fn key_at(outline: &NSOutlineView, row: isize) -> Option<K> {
        let item = (row >= 0).then(|| outline.itemAtRow(row)).flatten()?;
        Self::key_of(&item)
    }

    /// The row of `key` in `outline` while it shows one.
    pub fn row_of(&self, outline: &NSOutlineView, key: &K) -> Option<usize> {
        let item = self.items.get(key)?;
        // SAFETY: The item is the one the data source hands to this view for the key.
        usize::try_from(unsafe { outline.rowForItem(Some(&item)) }).ok()
    }

    /// The keys of the selected rows of `outline`, from the top.
    pub fn selected(outline: &NSOutlineView) -> Vec<K> {
        (0..outline.numberOfRows())
            .filter(|row| outline.isRowSelected(*row))
            .filter_map(|row| Self::key_at(outline, row))
            .collect()
    }

    /// Selects the rows of `keys` that `outline` shows, and no others.
    pub fn select(&self, outline: &NSOutlineView, keys: &[K]) {
        let rows = NSMutableIndexSet::new();
        for row in keys.iter().filter_map(|key| self.row_of(outline, key)) {
            rows.addIndex(row);
        }
        outline.selectRowIndexes_byExtendingSelection(&rows, false);
    }

    /// The row a click or the context menu is about, else the selected one.
    pub fn chosen(outline: &NSOutlineView) -> Option<K> {
        let clicked = outline.clickedRow();
        Self::key_at(outline, if clicked < 0 { outline.selectedRow() } else { clicked })
    }

    /// Opens the row at `row` of `outline`, or closes it, as the user asked.
    pub fn toggle(outline: &NSOutlineView, row: isize) {
        let Some(item) = (row >= 0).then(|| outline.itemAtRow(row)).flatten() else {
            return;
        };
        // SAFETY: The item came from this outline view, which knows it.
        unsafe {
            if outline.isItemExpanded(Some(&item)) {
                outline.collapseItem(Some(&item));
            } else {
                outline.expandItem(Some(&item));
            }
        }
    }
}

/// The owner of an outline view of keyed rows: what its rows are and show, and which of them stand open.
pub trait TreeOwner: MainThreadOnly + ClassType + Sized + 'static {
    type Key: Clone + Eq + Hash + 'static;

    fn tree(&self) -> &KeyedTree<Self::Key>;

    /// Runs `read` with the rows below `parent`, or the top ones for none.
    fn with_children<R>(&self, parent: Option<&Self::Key>, read: impl FnOnce(&[Self::Key]) -> R) -> R;

    fn cell(&self, key: &Self::Key) -> Option<Retained<NSView>>;

    /// Whether the row of `key` can open: while others are below it, unless the owner reads them only as it opens.
    fn expandable(&self, key: &Self::Key) -> bool {
        self.with_children(Some(key), |children| !children.is_empty())
    }

    /// How the row of `key`, the `place`th below its parent, stands after a reload; asked only for rows that can open.
    fn fold(&self, key: &Self::Key, place: usize) -> Fold;

    fn user_toggled(&self, key: Self::Key, open: bool);

    /// A row opened or closed; an owner that also follows what the tree did itself answers this too.
    fn toggled(&self, toggled: Toggled<Self::Key>) {
        if toggled.by_user {
            self.user_toggled(toggled.key, toggled.open);
        }
    }

    /// Opens and closes the rows of `outline` below `parent`, or all of them, as [`TreeOwner::fold`] says.
    fn unfold(&self, outline: &NSOutlineView, parent: Option<&Self::Key>) {
        let children = |parent: Option<&Self::Key>| self.with_children(parent, <[Self::Key]>::to_vec);
        self.tree().unfold(outline, parent, children, |key, place| {
            if self.expandable(key) {
                self.fold(key, place)
            } else {
                Fold::Leaf
            }
        });
    }
}

/// The rows of the outline view of a [`TreeOwner`]; a row opens as [`TreeOwner::expandable`] says.
pub fn tree_rows<O: TreeOwner>() -> OutlineRows<O> {
    fn key_of<O: TreeOwner>(item: &AnyObject) -> Option<O::Key> {
        KeyedTree::<O::Key>::key_of(item)
    }
    fn count<O: TreeOwner>(owner: &O, item: Option<&AnyObject>) -> usize {
        match item.map(key_of::<O>) {
            None => owner.with_children(None, <[O::Key]>::len),
            Some(Some(key)) => owner.with_children(Some(&key), <[O::Key]>::len),
            Some(None) => 0,
        }
    }
    OutlineRows::new(
        |owner: &O, _, item| count(owner, item),
        |owner, _, item, index| {
            let parent = match item {
                Some(item) => Some(key_of::<O>(item)?),
                None => None,
            };
            let key = owner.with_children(parent.as_ref(), |children| children.get(index).cloned())?;
            Some(owner.tree().item(owner.mtm(), &key).into())
        },
        |owner, _, item| key_of::<O>(item).is_some_and(|key| owner.expandable(&key)),
        |owner, _, item| owner.cell(&key_of::<O>(item)?),
    )
    .on_expansion(|owner, notification, open| {
        if let Some(toggled) = owner.tree().toggled(notification, open) {
            owner.toggled(toggled);
        }
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Two sections with a group each, and a file in each group.
    fn children(parent: Option<&&'static str>) -> Vec<&'static str> {
        match parent {
            None => vec!["a", "b"],
            Some(&"a") => vec!["a1"],
            Some(&"b") => vec!["b1"],
            Some(&"a1") => vec!["a1x"],
            Some(&"b1") => vec!["b1x"],
            Some(_) => Vec::new(),
        }
    }

    fn arranged(
        parent: Option<&&'static str>,
        fold: impl Fn(&&'static str, usize) -> Fold,
    ) -> Vec<(&'static str, bool)> {
        let acts = RefCell::new(Vec::new());
        arrange(parent, &children, &fold, &|key, open| {
            acts.borrow_mut().push((*key, open))
        });
        acts.into_inner()
    }

    #[test]
    fn a_row_opens_before_the_ones_below_it() {
        let open = |key: &&'static str, _| if key.len() < 3 { Fold::Open } else { Fold::Leaf };
        assert_eq!(
            arranged(None, open),
            [("a", true), ("a1", true), ("b", true), ("b1", true)]
        );
        assert_eq!(
            arranged(Some(&"b"), open),
            [("b1", true)],
            "only what is below the parent"
        );
    }

    #[test]
    fn below_a_closed_row_nothing_is_arranged_and_below_a_kept_one_it_is() {
        let fold = |key: &&'static str, _| match *key {
            "a" => Fold::Closed,
            "b" => Fold::Kept,
            _ => Fold::Open,
        };
        assert_eq!(arranged(None, fold), [("a", false), ("b1", true), ("b1x", true)]);
        assert!(arranged(None, |_, _| Fold::Leaf).is_empty());
    }

    #[test]
    fn the_place_among_the_siblings_can_decide() {
        let first = |_: &&'static str, place| if place == 0 { Fold::Open } else { Fold::Closed };
        assert_eq!(
            arranged(None, first),
            [("a", true), ("a1", true), ("a1x", true), ("b", false)]
        );
    }
}
