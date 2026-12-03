//! The ordered list with one item selected that holds a window's workspaces and a workspace's tabs.

use std::rc::Rc;

/// What an ordered list finds its items by.
pub trait Keyed {
    /// The item's id, unique in the app.
    type Id: Copy + Eq;

    /// The item's id.
    fn key(&self) -> Self::Id;
}

/// Items in the order the user sees them, at most one of them selected.
#[derive(Debug)]
pub struct Ordered<T: Keyed> {
    items: Vec<Rc<T>>,
    selected: Option<T::Id>,
}

impl<T: Keyed> Clone for Ordered<T> {
    fn clone(&self) -> Self {
        Ordered {
            items: self.items.clone(),
            selected: self.selected,
        }
    }
}

impl<T: Keyed> Default for Ordered<T> {
    fn default() -> Self {
        Ordered::new()
    }
}

impl<T: Keyed> Ordered<T> {
    /// A list without items.
    pub fn new() -> Ordered<T> {
        Ordered {
            items: Vec::new(),
            selected: None,
        }
    }

    /// The items in their order.
    pub fn items(&self) -> &[Rc<T>] {
        &self.items
    }

    /// Whether it has no items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How many items it has.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// The ids of the items in their order.
    pub fn ids(&self) -> Vec<T::Id> {
        self.items.iter().map(|item| item.key()).collect()
    }

    /// Whether item `id` is one of them.
    pub fn contains(&self, id: T::Id) -> bool {
        self.position(id).is_some()
    }

    /// Item `id`.
    pub fn get(&self, id: T::Id) -> Option<Rc<T>> {
        self.items.iter().find(|item| item.key() == id).cloned()
    }

    /// The place of item `id`.
    pub fn position(&self, id: T::Id) -> Option<usize> {
        self.items.iter().position(|item| item.key() == id)
    }

    /// The id of the selected item.
    pub fn selected_id(&self) -> Option<T::Id> {
        self.selected
    }

    /// The selected item.
    pub fn selected(&self) -> Option<Rc<T>> {
        self.get(self.selected?)
    }

    /// Selects item `id`; whether that changed the selection.
    pub fn select(&mut self, id: T::Id) -> bool {
        if self.position(id).is_none() {
            return false;
        }
        self.selected.replace(id) != Some(id)
    }

    /// Adds `item` at the end.
    pub fn push(&mut self, item: Rc<T>) {
        self.items.push(item);
    }

    /// Adds `item` right after the selected one, at the end without a selection, as browsers open a new tab.
    pub fn insert_after_selected(&mut self, item: Rc<T>) {
        let at = self
            .selected
            .and_then(|id| self.position(id))
            .map_or(self.items.len(), |index| index + 1);
        self.items.insert(at, item);
    }

    /// Takes item `id` out; when it was selected, the one that took its place is, else the one before it.
    pub fn remove(&mut self, id: T::Id) -> Option<Rc<T>> {
        let at = self.position(id)?;
        let item = self.items.remove(at);
        if self.selected == Some(id) {
            self.selected = self
                .items
                .get(at.min(self.items.len().saturating_sub(1)))
                .map(|next| next.key());
        }
        Some(item)
    }

    /// Moves item `id` to `index`, or to the end past it.
    pub fn move_to(&mut self, id: T::Id, index: usize) {
        if let Some(at) = self.position(id) {
            let item = self.items.remove(at);
            self.items.insert(index.min(self.items.len()), item);
        }
    }

    /// Puts the items `ids` into that order at the places they hold among the others, as the user dragged them in a
    /// window's tab bar; unknown ids leave the order as it is. Whether the order changed.
    pub fn arrange(&mut self, ids: &[T::Id]) -> bool {
        let mut places: Vec<usize> = ids.iter().filter_map(|id| self.position(*id)).collect();
        if places.len() != ids.len() {
            return false;
        }
        places.sort_unstable();
        let items: Vec<Rc<T>> = ids.iter().filter_map(|id| self.get(*id)).collect();
        let mut changed = false;
        for (place, item) in places.into_iter().zip(items) {
            changed |= !Rc::ptr_eq(&self.items[place], &item);
            self.items[place] = item;
        }
        changed
    }

    /// The id of the item `step` places from the selected one, going round at either end.
    pub fn step(&self, step: isize) -> Option<T::Id> {
        let at = isize::try_from(self.position(self.selected?)?).ok()?;
        let count = isize::try_from(self.items.len()).ok()?;
        let next = usize::try_from((at + step).rem_euclid(count)).ok()?;
        self.items.get(next).map(|item| item.key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Item(u64);

    impl Keyed for Item {
        type Id = u64;

        fn key(&self) -> u64 {
            self.0
        }
    }

    fn list(ids: &[u64], selected: u64) -> Ordered<Item> {
        let mut list = Ordered::new();
        for id in ids {
            list.push(Rc::new(Item(*id)));
        }
        list.select(selected);
        list
    }

    fn ids(list: &Ordered<Item>) -> Vec<u64> {
        list.items().iter().map(|item| item.0).collect()
    }

    #[test]
    fn a_new_item_goes_right_after_the_selected_one() {
        let mut tabs = list(&[1, 2, 3], 1);
        tabs.insert_after_selected(Rc::new(Item(4)));
        assert_eq!(ids(&tabs), [1, 4, 2, 3]);
        let mut empty: Ordered<Item> = Ordered::new();
        empty.insert_after_selected(Rc::new(Item(9)));
        assert_eq!(ids(&empty), [9]);
        assert_eq!(empty.selected_id(), None);
    }

    #[test]
    fn closing_the_selected_item_selects_its_neighbour() {
        let mut tabs = list(&[1, 2, 3], 2);
        tabs.remove(2);
        assert_eq!(tabs.selected_id(), Some(3), "the one that took its place");
        tabs.remove(3);
        assert_eq!(tabs.selected_id(), Some(1), "the one before the last");
        tabs.remove(1);
        assert_eq!(tabs.selected_id(), None);
        assert!(tabs.is_empty());
        let mut others = list(&[1, 2, 3], 1);
        others.remove(3);
        assert_eq!(others.selected_id(), Some(1), "closing another keeps the selection");
    }

    #[test]
    fn steps_go_round() {
        let tabs = list(&[1, 2, 3], 3);
        assert_eq!(tabs.step(1), Some(1));
        assert_eq!(tabs.step(-1), Some(2));
    }

    #[test]
    fn a_dragged_tab_takes_its_new_place() {
        let mut tabs = list(&[1, 2, 3, 4], 1);
        tabs.move_to(1, 2);
        assert_eq!(ids(&tabs), [2, 3, 1, 4]);
        tabs.move_to(4, 0);
        assert_eq!(ids(&tabs), [4, 2, 3, 1]);
        tabs.move_to(2, 99);
        assert_eq!(ids(&tabs), [4, 3, 1, 2]);
        assert_eq!(tabs.selected_id(), Some(1));
        assert!(!tabs.select(99), "an unknown item is not selected");
    }

    #[test]
    fn the_order_of_a_tab_bar_comes_back_at_the_places_its_tabs_hold() {
        let mut tabs = list(&[1, 2, 3, 4, 5], 1);
        assert!(tabs.arrange(&[4, 2]));
        assert_eq!(
            ids(&tabs),
            [1, 4, 3, 2, 5],
            "a tab dragged in one window leaves the others in place"
        );
        assert!(tabs.arrange(&[5, 1, 3]));
        assert_eq!(ids(&tabs), [5, 4, 1, 2, 3]);
        assert!(!tabs.arrange(&[2, 9]));
        assert_eq!(ids(&tabs), [5, 4, 1, 2, 3], "an unknown tab changes nothing");
        assert!(!tabs.arrange(&[4, 1, 3]), "the order it has already");
        assert_eq!(tabs.selected_id(), Some(1));
    }
}
