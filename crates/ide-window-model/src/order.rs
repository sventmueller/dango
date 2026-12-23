//! The order of a window's tabs, decided from places and keys alone: tab group by tab group, stepping from one to the
//! next, which one follows a tab that closes, and where the documents of tabs a split takes in go.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

/// On which side of a tab another goes in the tab bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Before,
    After,
}

/// `tabs` group by group: each with the others of its group in the group's order, at the place of the first of them.
/// `key` names a tab in what `group` answers, the keys of the tab's group.
pub fn by_group<T: Clone, K: Eq + Hash + Copy>(
    tabs: &[T],
    key: impl Fn(&T) -> K,
    group: impl Fn(&T) -> Vec<K>,
) -> Vec<T> {
    let keys: Vec<K> = tabs.iter().map(key).collect();
    let by_key: HashMap<K, &T> = keys.iter().copied().zip(tabs).collect();
    let mut placed: HashSet<K> = HashSet::with_capacity(tabs.len());
    let mut ordered = Vec::with_capacity(tabs.len());
    for (tab, own) in tabs.iter().zip(&keys) {
        if placed.contains(own) {
            continue;
        }
        for member in group(tab) {
            if let Some(found) = by_key.get(&member)
                && placed.insert(member)
            {
                ordered.push((*found).clone());
            }
        }
        if placed.insert(*own) {
            ordered.push(tab.clone());
        }
    }
    ordered
}

/// The place after `at` among `count`, or before it, around the ends.
pub fn step(at: usize, count: usize, next: bool) -> usize {
    let step = if next { 1 } else { count - 1 };
    (at + step) % count
}

/// The place of the tab that comes to the front when the one at `at` of `count` closes, as AppKit picks it: the next
/// one, else the one before.
pub fn neighbour(at: usize, count: usize) -> Option<usize> {
    if at + 1 < count {
        Some(at + 1)
    } else {
        at.checked_sub(1)
    }
}

/// The places among a tab bar's that tabs now at `current` get in their order; none if they are in order already.
pub fn sorted_places(current: &[usize]) -> Option<Vec<usize>> {
    let mut places = current.to_vec();
    places.sort_unstable();
    (places != current).then_some(places)
}

/// Puts `tab` beside `anchor` among `tabs`, at the end when `anchor` is none of them; a tab among them stays.
pub fn put_beside<T>(tabs: &mut Vec<Rc<T>>, tab: &Rc<T>, anchor: &Rc<T>, order: Order) {
    if tabs.iter().any(|kept| Rc::ptr_eq(kept, tab)) {
        return;
    }
    let index = match tabs.iter().position(|kept| Rc::ptr_eq(kept, anchor)) {
        Some(at) if order == Order::Before => at,
        Some(at) => at + 1,
        None => tabs.len(),
    };
    tabs.insert(index, tab.clone());
}

/// Brings what a workspace kept in line with its tabs `open` now: those that closed leave `together`, the tabs of its
/// tab group, and `apart`, those in windows of their own with where they were; those that opened since go to the end
/// of `together`.
pub fn follow_open<T, P>(together: &mut Vec<Rc<T>>, apart: &mut Vec<(Rc<T>, P)>, open: &[Rc<T>]) {
    let is_open = |tab: &Rc<T>| open.iter().any(|own| Rc::ptr_eq(own, tab));
    together.retain(is_open);
    apart.retain(|(tab, _)| is_open(tab));
    for tab in open {
        let known = together
            .iter()
            .chain(apart.iter().map(|(tab, _)| tab))
            .any(|own| Rc::ptr_eq(own, tab));
        if !known {
            together.push(tab.clone());
        }
    }
}

/// Where the documents of other tabs go in the pane of the tab at `own` that takes them in, asked in the order of the
/// tab bar: those of tabs before it before its own documents, the others at the end.
pub struct TakingIn {
    own: usize,
    before: usize,
}

impl TakingIn {
    pub fn new(own: usize) -> TakingIn {
        TakingIn { own, before: 0 }
    }

    /// The place of the next document, of the tab at `tab`, in the pane that holds `held` documents now.
    pub fn place(&mut self, tab: usize, held: usize) -> usize {
        if tab < self.own {
            self.before += 1;
            self.before - 1
        } else {
            held
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_follow_their_groups_order_at_the_place_of_the_first_of_each() {
        let groups = [vec![3, 1], vec![4, 2]];
        let group = |tab: &i32| {
            groups
                .iter()
                .find(|group| group.contains(tab))
                .cloned()
                .unwrap_or_default()
        };
        assert_eq!(by_group(&[1, 2, 3, 4], |tab| *tab, group), [3, 1, 4, 2]);
    }

    #[test]
    fn windows_of_a_group_that_are_no_tabs_are_left_out_and_a_tab_missing_in_its_group_stays() {
        assert_eq!(by_group(&[1, 2], |tab| *tab, |_| vec![9, 2]), [2, 1]);
        assert_eq!(by_group(&[1, 2], |tab| *tab, |_| Vec::new()), [1, 2]);
    }

    #[test]
    fn stepping_goes_around_the_ends() {
        assert_eq!([step(0, 3, true), step(2, 3, true)], [1, 0]);
        assert_eq!([step(0, 3, false), step(2, 3, false)], [2, 1]);
        assert_eq!([step(0, 1, true), step(0, 1, false)], [0, 0]);
    }

    #[test]
    fn a_closing_tab_gives_way_to_the_next_else_the_one_before() {
        assert_eq!(neighbour(0, 3), Some(1));
        assert_eq!(neighbour(2, 3), Some(1));
        assert_eq!(neighbour(0, 1), None);
    }

    #[test]
    fn tabs_out_of_order_share_out_the_places_they_have() {
        assert_eq!(sorted_places(&[1, 3, 4]), None);
        assert_eq!(sorted_places(&[4, 1, 3]), Some(vec![1, 3, 4]));
    }

    #[test]
    fn a_split_takes_in_the_tabs_before_it_before_its_own_documents() {
        let mut taking = TakingIn::new(2);
        let mut pane = vec!["own"];
        for (tab, name) in [(0, "a"), (0, "b"), (1, "c"), (3, "d"), (4, "e")] {
            let at = taking.place(tab, pane.len());
            pane.insert(at, name);
        }
        assert_eq!(pane, ["a", "b", "c", "own", "d", "e"]);
    }

    fn tabs(names: &[char]) -> Vec<Rc<char>> {
        names.iter().copied().map(Rc::new).collect()
    }

    fn names(tabs: &[Rc<char>]) -> String {
        tabs.iter().map(|tab| **tab).collect()
    }

    #[test]
    fn a_tab_opened_off_screen_goes_beside_its_anchor() {
        let mut kept = tabs(&['a', 'b']);
        let (first, new, other) = (kept[0].clone(), Rc::new('n'), Rc::new('o'));
        put_beside(&mut kept, &new, &first, Order::After);
        put_beside(&mut kept, &other, &first, Order::Before);
        assert_eq!(names(&kept), "oanb");
    }

    #[test]
    fn a_tab_without_an_anchor_goes_to_the_end_and_one_there_already_stays() {
        let mut kept = tabs(&['a', 'b']);
        let (first, new) = (kept[0].clone(), Rc::new('n'));
        put_beside(&mut kept, &new, &new, Order::After);
        put_beside(&mut kept, &first, &new, Order::After);
        assert_eq!(names(&kept), "abn");
    }

    #[test]
    fn closed_tabs_leave_and_new_ones_come_after_the_others() {
        let all = tabs(&['a', 'b', 'c', 'd', 'e']);
        let mut together = vec![all[2].clone(), all[0].clone()];
        let mut apart = vec![(all[1].clone(), 10), (all[3].clone(), 20)];
        let open = [all[0].clone(), all[3].clone(), all[4].clone()];
        follow_open(&mut together, &mut apart, &open);
        assert_eq!(names(&together), "ae");
        assert_eq!(apart, [(all[3].clone(), 20)]);
    }
}
