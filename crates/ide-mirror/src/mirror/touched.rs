//! The paths that changed on the server and in the copy through this Mac while a round is under way: what the round
//! listed or fetched of them may be older than what the copy holds since, so it leaves them to the next one.

use std::collections::BTreeSet;

#[derive(Debug, Default)]
pub(super) struct Touched(BTreeSet<String>);

impl Touched {
    /// The file or folder `path` was written, renamed or deleted.
    pub(super) fn add(&mut self, path: &str) {
        self.0.insert(path.to_string());
    }

    /// A round begins, and what it lists includes everything up to now.
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// Whether `path`, a folder it lies in or something inside it changed.
    pub(super) fn covers(&self, path: &str) -> bool {
        let folders = path.match_indices('/').filter_map(|(at, _)| path.get(..at));
        let inside = format!("{path}/");
        self.0.contains(path)
            || folders.into_iter().any(|folder| self.0.contains(folder))
            || (self.0.range(inside.clone()..).next()).is_some_and(|next| next.starts_with(&inside))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_covers_its_path_what_lies_in_it_and_the_folders_around_it() {
        let mut touched = Touched::default();
        touched.add("src/a");
        for path in ["src/a", "src/a/b.rs", "src"] {
            assert!(touched.covers(path), "{path}");
        }
        for path in ["src/ab", "src/b", "a", "sr"] {
            assert!(!touched.covers(path), "{path}");
        }
        touched.clear();
        assert!(!touched.covers("src/a"));
    }
}
