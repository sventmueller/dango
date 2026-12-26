//! The documents the user closed in a window, which open again one by one, the last closed first, and where each goes
//! back to (docs/phase-38.md, E563).

use ide_layout::panes::{PaneId, Place};

use crate::order::Order;

/// How many closed documents a window keeps.
const KEPT: usize = 20;

/// Where a document stood as it closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stood<I> {
    index: usize,
    split: Option<(PaneId, Place<I>)>,
    /// The documents of the part of the split its pane stood beside, of which the place names one.
    neighbours: Vec<I>,
}

/// Where a closed document goes as it opens again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back<I> {
    /// To this place among the panes of a split window tab, or of one that is split anew.
    Panes(Place<I>),
    /// Beside this document: in its pane while the window tab is split, else in a window tab of its own.
    Beside(I, Order),
    /// Where any new document goes, as the window shows none.
    Anywhere,
}

impl<I: Copy + Eq> Stood<I> {
    /// A document at `index` among those of the window, tab by tab and pane by pane; `split` is its pane and its place
    /// there while the window tab was split.
    pub fn new(index: usize, split: Option<(PaneId, Place<I>)>) -> Stood<I> {
        Stood {
            index,
            split,
            neighbours: Vec::new(),
        }
    }

    /// The document stood alone in a pane beside the part of the split that holds `neighbours`.
    pub fn beside(self, neighbours: Vec<I>) -> Stood<I> {
        Stood { neighbours, ..self }
    }

    pub fn neighbours(&self) -> &[I] {
        &self.neighbours
    }

    /// Where the document goes now that the window shows the documents `open`, in the order the index counts, and a
    /// split window tab with the panes `has_pane` knows.
    pub fn back(&self, open: &[I], has_pane: impl Fn(PaneId) -> bool) -> Back<I> {
        if let Some((_, place)) = self.split {
            let still_there = match place {
                Place::Into(pane, _) => has_pane(pane),
                Place::Beside { anchor, .. } | Place::Ahead { anchor, .. } | Place::Around { first: anchor, .. } => {
                    open.contains(&anchor)
                }
                Place::Active => false,
            };
            if still_there {
                return Back::Panes(place);
            }
        }
        match (open.first(), self.index.min(open.len()).checked_sub(1)) {
            (None, _) => Back::Anywhere,
            (Some(first), None) => Back::Beside(*first, Order::Before),
            (Some(first), Some(before)) => Back::Beside(*open.get(before).unwrap_or(first), Order::After),
        }
    }
}

/// A closed document `I` with what opens it again.
#[derive(Debug)]
pub struct Entry<T, I> {
    pub what: T,
    pub id: I,
    pub stood: Stood<I>,
}

/// The documents the user closed in a window.
#[derive(Debug)]
pub struct Closed<T, I> {
    /// The last one closed at the end.
    entries: Vec<Entry<T, I>>,
}

impl<T, I> Default for Closed<T, I> {
    fn default() -> Closed<T, I> {
        Closed { entries: Vec::new() }
    }
}

impl<T, I: Copy + Eq> Closed<T, I> {
    /// Keeps `entry` as the last one closed; the oldest goes once there are too many.
    pub fn push(&mut self, entry: Entry<T, I>) {
        if self.entries.len() >= KEPT {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }

    /// Takes out the one closed last.
    pub fn pop(&mut self) -> Option<Entry<T, I>> {
        self.entries.pop()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// The document `was`, which stood at `stood`, is open again as `now` in `pane`, so those closed before it that
    /// name it or its pane find them.
    pub fn came_back(&mut self, was: I, stood: &Stood<I>, now: I, pane: Option<PaneId>) {
        let panes = stood.split.map(|(old, _)| old).zip(pane);
        let follow = |id: PaneId| panes.filter(|(old, _)| *old == id).map_or(id, |(_, new)| new);
        let named = |id: &mut I| {
            if *id == was {
                *id = now;
            }
        };
        for stood in self.entries.iter_mut().map(|entry| &mut entry.stood) {
            stood.neighbours.iter_mut().for_each(named);
            let Some((own, place)) = &mut stood.split else { continue };
            *own = follow(*own);
            match place {
                Place::Into(id, _) => *id = follow(*id),
                Place::Beside { anchor, .. } | Place::Ahead { anchor, .. } => named(anchor),
                Place::Around { first, last, .. } => {
                    named(first);
                    named(last);
                }
                Place::Active => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_layout::panes::{Node, PaneTree, Side};

    use super::*;

    fn entry(id: u32, stood: Stood<u32>) -> Entry<(), u32> {
        Entry { what: (), id, stood }
    }

    #[test]
    fn the_last_closed_comes_first_and_the_oldest_beyond_the_limit_goes() {
        let mut closed = Closed::default();
        assert!(closed.is_empty() && closed.pop().is_none());
        for id in 0..22 {
            closed.push(entry(id, Stood::new(0, None)));
        }
        let ids: Vec<u32> = std::iter::from_fn(|| closed.pop()).map(|entry| entry.id).collect();
        assert_eq!(ids, (2..22).rev().collect::<Vec<u32>>());
        closed.push(entry(1, Stood::new(0, None)));
        closed.clear();
        assert!(closed.is_empty());
    }

    #[test]
    fn a_tab_goes_back_to_its_index_or_the_end_of_a_shorter_bar() {
        let back = |index, open: &[u32]| Stood::new(index, None).back(open, |_| true);
        assert_eq!(back(0, &[1, 2]), Back::Beside(1, Order::Before));
        assert_eq!(back(1, &[1, 2]), Back::Beside(1, Order::After));
        assert_eq!(back(2, &[1, 2]), Back::Beside(2, Order::After));
        assert_eq!(back(7, &[1, 2]), Back::Beside(2, Order::After));
        assert_eq!(back(0, &[]), Back::Anywhere);
        assert_eq!(back(3, &[]), Back::Anywhere);
    }

    #[test]
    fn a_document_of_a_split_goes_back_into_its_pane_while_that_is_there() {
        let pane = PaneId::from_number(2);
        let stood = Stood::new(3, Some((pane, Place::Into(pane, Some(1)))));
        assert_eq!(
            stood.back(&[1, 2, 3], |id| id == pane),
            Back::Panes(Place::Into(pane, Some(1)))
        );
        assert_eq!(stood.back(&[1, 2, 3], |_| false), Back::Beside(3, Order::After));
        let beside = Place::Ahead {
            anchor: 2,
            side: Side::Right,
        };
        let stood = Stood::new(0, Some((pane, beside)));
        assert_eq!(stood.back(&[1, 2], |_| false), Back::Panes(beside));
        assert_eq!(stood.back(&[1], |_| false), Back::Beside(1, Order::Before));
    }

    /// Closes `id` in `tree` as a window does, keeping where it stood.
    fn close(tree: &mut PaneTree<u32>, closed: &mut Closed<(), u32>, id: u32) {
        let index = tree.documents().iter().position(|other| *other == id).unwrap();
        let split = tree
            .is_split()
            .then(|| tree.pane_of(id).zip(tree.place_of(id)))
            .flatten();
        let stood = Stood::new(index, split).beside(tree.neighbours_of(id));
        closed.push(entry(id, stood));
        tree.take(id);
    }

    /// Opens every closed document again, each under its number and ten.
    fn reopen(tree: &mut PaneTree<u32>, closed: &mut Closed<(), u32>) {
        while let Some(entry) = closed.pop() {
            let place = match entry.stood.back(&tree.documents(), |id| tree.pane(id).is_some()) {
                Back::Panes(place) => tree.widened(place, entry.stood.neighbours()),
                Back::Anywhere => Place::Active,
                Back::Beside(..) => panic!("the split came apart"),
            };
            let now = entry.id + 10;
            let pane = tree.insert(now, place);
            closed.came_back(entry.id, &entry.stood, now, Some(pane));
        }
    }

    #[test]
    fn a_document_comes_back_beside_a_whole_split_whose_documents_closed_and_opened_too() {
        let at = |anchor, side| Place::Beside {
            anchor,
            side,
            companion: false,
        };
        for order in [[1, 2, 3], [1, 3, 2], [3, 1, 2], [2, 1, 3]] {
            let mut tree = PaneTree::new();
            tree.insert(1, Place::Active);
            tree.insert(2, at(1, Side::Right));
            tree.insert(3, at(2, Side::Below));
            let mut closed = Closed::default();
            for id in order {
                close(&mut tree, &mut closed, id);
            }
            reopen(&mut tree, &mut closed);
            let Node::Split(root) = tree.root() else {
                panic!("no split")
            };
            let parts: Vec<Vec<u32>> = (root.children().iter())
                .map(|child| {
                    let panes = match child {
                        Node::Pane(pane) => vec![*pane],
                        Node::Split(split) => (split.children().iter())
                            .filter_map(|child| match child {
                                Node::Pane(pane) => Some(*pane),
                                Node::Split(_) => None,
                            })
                            .collect(),
                    };
                    panes.into_iter().filter_map(|id| tree.pane(id)?.front()).collect()
                })
                .collect();
            assert!(root.side_by_side(), "{order:?}");
            assert_eq!(parts, [vec![11], vec![12, 13]], "{order:?}");
        }
    }

    #[test]
    fn a_split_comes_back_as_it_was_though_its_documents_and_panes_have_other_ids() {
        let mut tree = PaneTree::new();
        tree.insert(1, Place::Active);
        let right = Place::Beside {
            anchor: 1,
            side: Side::Right,
            companion: false,
        };
        let second = tree.insert(2, right);
        tree.insert(3, Place::Into(second, None));
        let mut closed = Closed::default();
        for id in [3, 1, 2] {
            close(&mut tree, &mut closed, id);
        }
        assert!(tree.is_empty());
        reopen(&mut tree, &mut closed);
        let panes: Vec<Vec<u32>> = tree
            .all()
            .into_iter()
            .filter_map(|id| tree.pane(id))
            .map(|pane| pane.documents().to_vec())
            .collect();
        assert_eq!(panes, [vec![11], vec![12, 13]]);
    }
}
