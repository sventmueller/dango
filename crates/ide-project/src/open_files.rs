//! The open documents of a change across many files, looked up by the file they show (E328): every path is resolved
//! once, off the main thread, instead of once per open document and changed file there; before the change applies,
//! [`OpenFiles::holds`] tells whether the documents still show what they showed when the paths were resolved.

use std::collections::HashMap;
use std::hash::Hash;
use std::path::{Path, PathBuf};

/// The open documents by the files they show, with their links resolved.
#[derive(Debug, Clone)]
pub struct OpenFiles<K> {
    shown: HashMap<K, PathBuf>,
    by_file: HashMap<PathBuf, Vec<K>>,
}

impl<K> Default for OpenFiles<K> {
    fn default() -> Self {
        OpenFiles {
            shown: HashMap::new(),
            by_file: HashMap::new(),
        }
    }
}

impl<K: Copy + Eq + Hash> OpenFiles<K> {
    /// Indexes `shown`, each open document's key with the path it shows, in the order a lookup prefers them; reads
    /// the file system, so it belongs on a background thread.
    pub fn resolve(shown: Vec<(K, PathBuf)>) -> OpenFiles<K> {
        let mut by_file: HashMap<PathBuf, Vec<K>> = HashMap::new();
        for (key, path) in &shown {
            let resolved = resolve(path);
            if resolved != *path {
                by_file.entry(resolved).or_default().push(*key);
            }
            by_file.entry(path.clone()).or_default().push(*key);
        }
        OpenFiles {
            shown: shown.into_iter().collect(),
            by_file,
        }
    }

    /// Whether `now`, the open documents as they are, are those the index was made of, each showing the same path.
    pub fn holds(&self, now: &[(K, PathBuf)]) -> bool {
        now.len() == self.shown.len() && now.iter().all(|(key, path)| self.shown.get(key) == Some(path))
    }

    /// The first document that shows `file`, a path with its links resolved or as a document shows it.
    pub fn find(&self, file: &Path) -> Option<K> {
        self.by_file.get(file).and_then(|keys| keys.first().copied())
    }

    /// The documents that show `from`, or a file below it, each with the path to show once it is named `to`.
    pub fn moved(&self, from: &Path, to: &Path) -> HashMap<K, PathBuf> {
        let resolved = self
            .by_file
            .iter()
            .flat_map(|(file, keys)| keys.iter().map(move |key| (*key, file)));
        let shown = self.shown.iter().map(|(key, path)| (*key, path));
        // The path a document shows comes last, so that it wins over the file a link there leads to.
        resolved
            .chain(shown)
            .filter_map(|(key, path)| Some((key, rebased(path, from, to)?)))
            .collect()
    }

    /// The first document that shows `path` once its links are resolved; reads the file system.
    pub fn find_resolved(&self, path: &Path) -> Option<K> {
        self.find(&resolve(path)).or_else(|| self.find(path))
    }

    /// The path the document `key` showed when the index was made.
    pub fn shown(&self, key: K) -> Option<&Path> {
        self.shown.get(&key).map(PathBuf::as_path)
    }
}

/// `path` as it is named once `from`, which it is or lies below, is `to`; `None` for a path elsewhere.
pub fn rebased(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}

/// `path` with its links resolved; of a file that is gone, as one just renamed away, its folder's; else as given.
pub fn resolve(path: &Path) -> PathBuf {
    path.canonicalize()
        .ok()
        .or_else(|| Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?)))
        .unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch;

    #[test]
    fn a_document_is_found_by_the_path_it_shows_and_by_its_resolved_file() {
        let root = scratch("open-files-links");
        let real = root.path().canonicalize().unwrap();
        std::fs::write(real.join("a.rs"), "a").unwrap();
        std::os::unix::fs::symlink(real.join("a.rs"), real.join("link.rs")).unwrap();
        let open = OpenFiles::resolve(vec![(1, real.join("link.rs")), (2, real.join("b.rs"))]);
        assert_eq!(open.find(&real.join("a.rs")), Some(1), "through the link");
        assert_eq!(open.find(&real.join("link.rs")), Some(1), "as shown");
        assert_eq!(open.find(&real.join("b.rs")), Some(2), "a file not written yet");
        assert_eq!(open.find(&real.join("c.rs")), None);
        assert_eq!(open.find_resolved(&real.join("link.rs")), Some(1));
        assert_eq!(open.shown(2), Some(real.join("b.rs").as_path()));
    }

    #[test]
    fn two_documents_of_one_file_are_both_found_the_first_preferred() {
        let root = scratch("open-files-both");
        let real = root.path().canonicalize().unwrap();
        std::fs::write(real.join("a.rs"), "a").unwrap();
        let open = OpenFiles::resolve(vec![(7, real.join("a.rs")), (3, real.join("a.rs"))]);
        assert_eq!(open.find(&real.join("a.rs")), Some(7));
        assert_eq!(open.moved(&real.join("a.rs"), &real.join("b.rs")).len(), 2);
    }

    #[test]
    fn the_documents_below_a_moved_folder_follow_it() {
        let root = scratch("open-files-moved");
        let real = root.path().canonicalize().unwrap();
        std::fs::create_dir_all(real.join("a/deep")).unwrap();
        std::fs::write(real.join("a/deep/x.rs"), "").unwrap();
        std::os::unix::fs::symlink("deep/x.rs", real.join("a/link.rs")).unwrap();
        let open = OpenFiles::resolve(vec![
            (1, real.join("a/deep/x.rs")),
            (2, real.join("a/link.rs")),
            (3, real.join("ab.rs")),
        ]);
        let moved = open.moved(&real.join("a"), &real.join("b"));
        assert_eq!(
            moved,
            HashMap::from([(1, real.join("b/deep/x.rs")), (2, real.join("b/link.rs"))])
        );
        let file = open.moved(&real.join("a/deep/x.rs"), &real.join("y.rs"));
        assert_eq!(file, HashMap::from([(1, real.join("y.rs")), (2, real.join("y.rs"))]));
    }

    #[test]
    fn the_index_holds_only_while_every_document_shows_what_it_showed() {
        let open = OpenFiles::resolve(vec![(1, PathBuf::from("/nowhere/a")), (2, PathBuf::from("/nowhere/b"))]);
        assert!(
            open.holds(&[(2, "/nowhere/b".into()), (1, "/nowhere/a".into())]),
            "in any order"
        );
        assert!(!open.holds(&[(1, "/nowhere/a".into())]), "one closed");
        assert!(
            !open.holds(&[
                (1, "/nowhere/a".into()),
                (2, "/nowhere/b".into()),
                (3, "/nowhere/c".into())
            ]),
            "one opened"
        );
        assert!(
            !open.holds(&[(1, "/nowhere/a".into()), (2, "/nowhere/renamed".into())]),
            "one renamed"
        );
    }
}
