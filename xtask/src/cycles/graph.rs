//! A directed graph of named nodes with weighted edges: its strongly connected components, and for one of them a small
//! set of edges whose removal leaves no cycle.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The edges by where they start and end, each with its weight, at least 1.
pub(super) type Edges<'a> = BTreeMap<(&'a str, &'a str), usize>;

/// The components of more than one node, each sorted, in the order of their first node.
pub(super) fn components<'a>(edges: &Edges<'a>) -> Vec<Vec<&'a str>> {
    let mut search = Search {
        next: neighbours(edges),
        ..Search::default()
    };
    let nodes: Vec<&str> = search.next.keys().copied().collect();
    for node in nodes {
        if !search.index.contains_key(node) {
            search.visit(node);
        }
    }
    let mut found = search.found;
    found.sort();
    found
}

fn neighbours<'a>(edges: &Edges<'a>) -> BTreeMap<&'a str, Vec<&'a str>> {
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (from, to) in edges.keys() {
        next.entry(from).or_default().push(to);
    }
    next
}

/// Tarjan's search for strongly connected components.
#[derive(Default)]
struct Search<'a> {
    next: BTreeMap<&'a str, Vec<&'a str>>,
    index: BTreeMap<&'a str, usize>,
    /// The nodes visited whose component is still open.
    stack: Vec<&'a str>,
    found: Vec<Vec<&'a str>>,
}

impl<'a> Search<'a> {
    /// The lowest index that `node` reaches among the open nodes.
    fn visit(&mut self, node: &'a str) -> usize {
        let own = self.index.len();
        self.index.insert(node, own);
        self.stack.push(node);
        let mut low = own;
        for next in self.next.get(node).cloned().unwrap_or_default() {
            let reached = match self.index.get(next) {
                None => self.visit(next),
                Some(&index) if self.stack.contains(&next) => index,
                Some(_) => continue,
            };
            low = low.min(reached);
        }
        if low == own {
            let start = self.stack.iter().position(|open| *open == node).unwrap_or_default();
            let mut component = self.stack.split_off(start);
            if component.len() > 1 {
                component.sort_unstable();
                self.found.push(component);
            }
        }
        low
    }
}

/// Edges inside `component` that together hold all its cycles, the lightest first. The least such set is NP-hard, so
/// this is the one an order of the nodes leaves pointing backwards once moving no single node makes it lighter.
pub(super) fn cuts<'a>(edges: &Edges<'a>, component: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    let weight = |from: &'a str, to: &'a str| -> isize {
        edges
            .get(&(from, to))
            .map_or(0, |weight| isize::try_from(*weight).unwrap_or(isize::MAX))
    };
    let mut order = component.to_vec();
    let balance = |node: &&'a str| -> isize {
        component
            .iter()
            .map(|other| weight(other, node) - weight(node, other))
            .sum()
    };
    order.sort_by_key(balance);
    let mut moved = true;
    while moved {
        moved = false;
        for node in component {
            let Some(at) = order.iter().position(|other| other == node) else {
                continue;
            };
            order.remove(at);
            let mut cost = 0;
            let mut costs = vec![cost];
            for other in &order {
                cost += weight(other, node).saturating_neg() + weight(node, other);
                costs.push(cost);
            }
            let best = (0..costs.len()).min_by_key(|place| costs[*place]).unwrap_or(at);
            let place = if costs[best] < costs[at] { best } else { at };
            moved |= place != at;
            order.insert(place, node);
        }
    }
    let place = |node: &str| order.iter().position(|other| *other == node);
    let mut back: Vec<(&str, &str)> = edges
        .keys()
        .filter(|(from, to)| match (place(from), place(to)) {
            (Some(from), Some(to)) => from > to,
            _ => false,
        })
        .copied()
        .collect();
    back.sort_by_key(|edge| (edges[edge], *edge));
    back
}

/// The shortest way from `from` to `to`, both included.
pub(super) fn way<'a>(edges: &Edges<'a>, from: &'a str, to: &'a str) -> Vec<&'a str> {
    let next = neighbours(edges);
    let mut seen = BTreeSet::from([from]);
    let mut queue = VecDeque::from([vec![from]]);
    while let Some(path) = queue.pop_front() {
        let Some(last) = path.last() else { continue };
        if *last == to {
            return path;
        }
        for node in next.get(last).into_iter().flatten() {
            if seen.insert(node) {
                let mut longer = path.clone();
                longer.push(node);
                queue.push_back(longer);
            }
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(list: &[(&'static str, &'static str, usize)]) -> Edges<'static> {
        list.iter().map(|(from, to, weight)| ((*from, *to), *weight)).collect()
    }

    #[test]
    fn components_are_the_nodes_that_reach_each_other() {
        let graph = edges(&[
            ("a", "b", 1),
            ("b", "c", 1),
            ("c", "a", 1),
            ("c", "d", 1),
            ("d", "e", 1),
            ("e", "d", 1),
            ("e", "f", 1),
        ]);
        assert_eq!(components(&graph), [vec!["a", "b", "c"], vec!["d", "e"]]);
        assert!(components(&edges(&[("a", "b", 1), ("a", "c", 1), ("b", "c", 1)])).is_empty());
    }

    #[test]
    fn the_cut_takes_the_light_edges_and_leaves_no_cycle() {
        let graph = edges(&[
            ("a", "b", 9),
            ("b", "a", 1),
            ("b", "c", 9),
            ("c", "a", 2),
            ("c", "d", 5),
            ("d", "c", 3),
        ]);
        let cut = cuts(&graph, &["a", "b", "c", "d"]);
        assert_eq!(cut, [("b", "a"), ("c", "a"), ("d", "c")]);
        let left: Edges = graph.into_iter().filter(|(edge, _)| !cut.contains(edge)).collect();
        assert!(components(&left).is_empty());
    }

    #[test]
    fn the_way_is_the_shortest() {
        let graph = edges(&[("a", "b", 1), ("b", "c", 1), ("c", "d", 1), ("b", "d", 1)]);
        assert_eq!(way(&graph, "a", "d"), ["a", "b", "d"]);
        assert!(way(&graph, "d", "a").is_empty());
    }
}
