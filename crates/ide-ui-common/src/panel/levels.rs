//! Which rows of a flat list, each at a level, lie below which: what an outline view asks its data source again and
//! again, answered from an index built once per list. It knows no AppKit.

use std::collections::HashMap;
use std::hash::Hash;

/// The rows below each row of a list and where each row stands in it, by the rows' keys.
#[derive(Debug, Clone)]
pub struct Levels<K> {
    top: Vec<K>,
    /// The rows one level under each row, by its index.
    below: Vec<Vec<K>>,
    /// The first row of each key.
    index: HashMap<K, usize>,
}

impl<K> Default for Levels<K> {
    fn default() -> Self {
        Levels {
            top: Vec::new(),
            below: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<K: Clone + Eq + Hash> Levels<K> {
    /// The index of `rows`, each with its level and key, a row before the ones below it. A row that skips a level or
    /// has none above it is below nothing.
    pub fn of<'a>(rows: impl IntoIterator<Item = (usize, &'a K)>) -> Levels<K>
    where
        K: 'a,
    {
        let mut levels = Levels::default();
        let mut open: Vec<(usize, usize)> = Vec::new();
        for (at, (level, key)) in rows.into_iter().enumerate() {
            levels.index.entry(key.clone()).or_insert(at);
            levels.below.push(Vec::new());
            while open.last().is_some_and(|&(_, above)| above >= level) {
                open.pop();
            }
            match open.last() {
                Some(&(parent, above)) if above + 1 == level => levels.below[parent].push(key.clone()),
                None if level == 0 => levels.top.push(key.clone()),
                _ => {}
            }
            open.push((at, level));
        }
        levels
    }

    /// The rows one level under the row of `parent`, or the top ones for none; none where `parent` has no row.
    pub fn children(&self, parent: Option<&K>) -> &[K] {
        let Some(parent) = parent else { return &self.top };
        let below = self.position(parent).and_then(|at| self.below.get(at));
        below.map_or(&[], Vec::as_slice)
    }

    /// Where the row of `key` stands in the list, the first one if it stands there twice.
    pub fn position(&self, key: &K) -> Option<usize> {
        self.index.get(key).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(rows: &[(usize, &'static str)]) -> Levels<&'static str> {
        Levels::of(rows.iter().map(|(level, key)| (*level, key)))
    }

    #[test]
    fn each_row_has_the_rows_one_level_below_until_its_level_comes_again() {
        let levels = levels(&[(0, "a"), (1, "a/file"), (2, "one"), (2, "two"), (0, "b"), (1, "three")]);
        assert_eq!(levels.children(None), ["a", "b"]);
        assert_eq!(levels.children(Some(&"a")), ["a/file"]);
        assert_eq!(levels.children(Some(&"a/file")), ["one", "two"]);
        assert_eq!(levels.children(Some(&"b")), ["three"]);
        assert!(levels.children(Some(&"three")).is_empty());
        assert!(levels.children(Some(&"gone")).is_empty());
        assert_eq!(levels.position(&"two"), Some(3));
        assert!(levels.position(&"b").is_some() && !levels.position(&"gone").is_some());
    }

    #[test]
    fn rows_that_skip_a_level_or_have_no_parent_are_below_nothing() {
        let levels = levels(&[(1, "orphan"), (0, "section"), (2, "deep"), (1, "a")]);
        assert_eq!(levels.children(None), ["section"]);
        assert_eq!(levels.children(Some(&"section")), ["a"]);
        assert!(levels.children(Some(&"deep")).is_empty());
        assert!(levels.position(&"orphan").is_some() && levels.position(&"deep").is_some());
    }

    #[test]
    fn a_key_listed_twice_is_found_at_its_first_row_and_shows_below_both() {
        let levels = levels(&[(0, "projects"), (1, "x"), (0, "all"), (1, "x")]);
        assert_eq!(levels.position(&"x"), Some(1));
        assert_eq!(levels.children(Some(&"projects")), ["x"]);
        assert_eq!(levels.children(Some(&"all")), ["x"]);
        assert!(Levels::<&str>::default().children(None).is_empty());
    }
}
