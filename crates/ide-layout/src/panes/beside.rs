//! New panes beside a part of the tree, and the way back for a document taken out: into its pane, or into a new one
//! beside the part its own stood beside (E563).

use std::ops::Range;

use super::{Node, PaneId, PaneTree, Place, Side, Split};

/// A part of the tree.
pub(super) enum Span {
    /// The whole tree.
    Root,
    /// These children of the split at the path.
    Children(Vec<usize>, Range<usize>),
}

impl<D: Copy + Eq> PaneTree<D> {
    /// The place that brings `document` back to where it is once it was taken out: its place in its pane, or a new pane
    /// beside the nearest one while it is alone in its own. None for a preview and for a document the tree does not
    /// hold.
    pub fn place_of(&self, document: D) -> Option<Place<D>> {
        let id = self.pane_of(document)?;
        let pane = self.pane(id).filter(|pane| pane.companion_of.is_none())?;
        if pane.count() > 1 {
            let index = pane.documents.iter().position(|doc| *doc == document);
            return Some(Place::Into(id, index));
        }
        let nearest = self.beside_neighbour(id).map(|(place, _)| place);
        nearest.or(Some(Place::Into(id, Some(0))))
    }

    /// The documents of the part of the tree that the pane of `document` stands beside, of which `place_of` names one;
    /// none while it shares its pane.
    pub fn neighbours_of(&self, document: D) -> Vec<D> {
        self.pane_of(document)
            .filter(|id| self.pane(*id).is_some_and(|pane| pane.count() == 1))
            .and_then(|id| self.beside_neighbour(id))
            .map(|(_, documents)| documents)
            .unwrap_or_default()
    }

    /// `place` beside all of the part that holds `neighbours`, as `neighbours_of` gave them, instead of beside one pane
    /// of it; `place` as it is once the part holds other documents or came apart.
    pub fn widened(&self, place: Place<D>, neighbours: &[D]) -> Place<D> {
        let (side, ahead) = match place {
            Place::Beside {
                side, companion: false, ..
            } => (side, false),
            Place::Ahead { side, .. } => (side, true),
            _ => return place,
        };
        let (Some(&first), Some(&last)) = (neighbours.first(), neighbours.last()) else {
            return place;
        };
        let held = self.span(first, last).map(|span| self.documents_of(self.nodes(&span)));
        let whole = held.is_some_and(|held| {
            held.len() == neighbours.len() && held.iter().all(|document| neighbours.contains(document))
        });
        if whole {
            Place::Around {
                first,
                last,
                side,
                ahead,
            }
        } else {
            place
        }
    }

    /// The place of a new pane where `pane` is, named by the document in front of the pane next to it, the one before it
    /// in its split, else the one after, and the documents of the part of the split up to there.
    fn beside_neighbour(&self, pane: PaneId) -> Option<(Place<D>, Vec<D>)> {
        let mut path = self.path_of_pane(pane)?;
        let index = path.pop()?;
        let split = self.root.split_at(&path)?;
        let side = if split.side_by_side { Side::Right } else { Side::Below };
        let front = |id: &PaneId| self.pane(*id).filter(|pane| pane.companion_of.is_none())?.front();
        let before = (0..index).rev().find_map(|at| {
            let anchor = split.children[at].panes().iter().rev().find_map(front)?;
            Some((anchor, at..index))
        });
        if let Some((anchor, part)) = before {
            let place = Place::Beside {
                anchor,
                side,
                companion: false,
            };
            return Some((place, self.documents_of(&split.children[part])));
        }
        let (anchor, part) = (index + 1..split.children.len()).find_map(|at| {
            let anchor = split.children[at].panes().iter().find_map(front)?;
            Some((anchor, index + 1..at + 1))
        })?;
        Some((Place::Ahead { anchor, side }, self.documents_of(&split.children[part])))
    }

    fn documents_of(&self, nodes: &[Node]) -> Vec<D> {
        nodes
            .iter()
            .flat_map(Node::panes)
            .filter_map(|id| self.pane(id))
            .flat_map(|pane| pane.documents.iter().copied())
            .collect()
    }

    fn nodes(&self, span: &Span) -> &[Node] {
        match span {
            Span::Root => std::slice::from_ref(&self.root),
            Span::Children(path, run) => (self.root.split_at(path))
                .and_then(|split| split.children.get(run.clone()))
                .unwrap_or_default(),
        }
    }

    /// The smallest part of the tree with the panes of `one` and `other`.
    pub(super) fn span(&self, one: D, other: D) -> Option<Span> {
        self.span_of_panes(self.pane_of(one)?, self.pane_of(other)?)
    }

    fn span_of_panes(&self, one: PaneId, other: PaneId) -> Option<Span> {
        let mut path = self.path_of_pane(one)?;
        let end = self.path_of_pane(other)?;
        let shared = path.iter().zip(&end).take_while(|(a, b)| a == b).count();
        if let (Some(&from), Some(&to)) = (path.get(shared), end.get(shared)) {
            path.truncate(shared);
            let run = from.min(to)..from.max(to) + 1;
            if run.len() < self.root.split_at(&path)?.children.len() {
                return Some(Span::Children(path, run));
            }
        }
        Some(match path.pop() {
            Some(index) => Span::Children(path, index..index + 1),
            None => Span::Root,
        })
    }

    /// A new, empty pane at `side` of `pane`: it joins a split that runs that way and takes half of the room of
    /// `pane`, else `pane` and the new one split the place of `pane` half and half. Shows every pane again.
    pub(crate) fn add_beside(&mut self, pane: PaneId, side: Side) -> Option<PaneId> {
        let span = self.span_of_panes(pane, pane)?;
        self.add_next_to(&span, side, false)
    }

    /// `add_beside` for a part of the tree, or with `ahead` a new pane that has the part at its `side`.
    pub(super) fn add_next_to(&mut self, span: &Span, side: Side, ahead: bool) -> Option<PaneId> {
        let side_by_side = side == Side::Right;
        let after = usize::from(!ahead);
        let Span::Children(path, run) = span else {
            self.zoomed = None;
            let new = self.new_pane();
            let mut split = self.new_split(side_by_side);
            let old = std::mem::replace(&mut self.root, Node::Pane(new));
            split.insert(0, old, 1.0);
            split.insert(after, Node::Pane(new), 0.5);
            self.root = Node::Split(split);
            return Some(new);
        };
        let same_way = self.root.split_at(path)?.side_by_side == side_by_side;
        self.zoomed = None;
        let new = self.new_pane();
        if same_way {
            let parent = self.root.split_at_mut(path)?;
            let (index, at) = if ahead {
                (run.start, run.start)
            } else {
                (run.end - 1, run.end)
            };
            let mut shares = parent.shares.clone();
            let half = shares.get(index).copied().unwrap_or(0.5) / 2.0;
            parent.insert(at, Node::Pane(new), 0.5);
            if let Some(own) = shares.get_mut(index) {
                *own = half;
            }
            shares.insert(at.min(shares.len()), half);
            parent.set_shares(&shares);
            return Some(new);
        }
        let mut split = self.new_split(side_by_side);
        // Only the children of a split that runs the other way can be some of several.
        let gathered = (run.len() > 1).then(|| self.new_split(!side_by_side));
        let parent = self.root.split_at_mut(path)?;
        let (part, share) = parent.take_run(run, gathered)?;
        split.insert(0, part, 1.0);
        split.insert(after, Node::Pane(new), 0.5);
        parent.children.insert(run.start, Node::Split(split));
        parent.shares.insert(run.start, share);
        Some(new)
    }
}

impl Split {
    /// Takes the children `run` out as one node, several of them in the empty split `gathered`, which runs the way this
    /// one does, with the share of the room they had together.
    fn take_run(&mut self, run: &Range<usize>, gathered: Option<Split>) -> Option<(Node, f64)> {
        let mut nodes: Vec<Node> = self.children.drain(run.clone()).collect();
        let shares: Vec<f64> = self.shares.drain(run.clone()).collect();
        let node = match gathered {
            Some(mut split) => {
                split.children = nodes;
                split.set_shares(&shares);
                Node::Split(split)
            }
            None => nodes.pop()?,
        };
        Some((node, shares.iter().sum()))
    }
}
