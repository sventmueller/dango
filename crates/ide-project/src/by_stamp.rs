//! Answers about a file kept while it stays the same, for files the main thread asks about many times a second, such as
//! the trusted folders: one `stat` instead of a read and a parse.

use std::collections::HashMap;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ide_core::LockIgnoringPoison;
use ide_core::stamp::Stamp;

/// What was worked out from files, by file and by key, kept while the file keeps its stamp: the answer to a question
/// about a file the main thread asks many times a second costs one `stat`. Without a file nothing is kept.
pub(crate) struct ByStamp<K, V> {
    files: Mutex<Option<Files<K, V>>>,
}

/// Each file's stamp when its values were worked out, and the values by key.
type Files<K, V> = HashMap<PathBuf, (Stamp, HashMap<K, V>)>;

impl<K: Eq + Hash, V: Clone> ByStamp<K, V> {
    /// Nothing kept yet; usable in a `static`.
    pub(crate) const fn new() -> ByStamp<K, V> {
        ByStamp {
            files: Mutex::new(None),
        }
    }

    /// What `work` makes of `file` for `key`, from what was kept if the file did not change since. A failed `work` keeps
    /// nothing, so the next question tries again.
    pub(crate) fn try_get<E>(&self, file: &Path, key: K, work: impl FnOnce() -> Result<V, E>) -> Result<V, E> {
        let Some(stamp) = Stamp::of(file) else {
            return work();
        };
        if let Some((seen, values)) = self.files.lock_ignoring_poison().get_or_insert_default().get(file)
            && *seen == stamp
            && let Some(value) = values.get(&key)
        {
            return Ok(value.clone());
        }
        let value = work()?;
        // A file that changed while it was read keeps no entry, so the next question reads it again.
        if Stamp::of(file) == Some(stamp) {
            let mut files = self.files.lock_ignoring_poison();
            let (seen, values) = files
                .get_or_insert_default()
                .entry(file.to_path_buf())
                .or_insert_with(|| (stamp, HashMap::new()));
            if *seen != stamp {
                *seen = stamp;
                values.clear();
            }
            values.insert(key, value.clone());
        }
        Ok(value)
    }
}

impl<K: Eq + Hash, V: Clone> Default for ByStamp<K, V> {
    fn default() -> ByStamp<K, V> {
        ByStamp::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_is_kept_until_the_file_changes_and_never_kept_without_a_file() {
        let dir = ide_core::testing::scratch("by-stamp");
        let path = dir.join("trust.json");
        let kept: ByStamp<&str, usize> = ByStamp::new();
        let mut runs = 0;
        let mut ask = |key| {
            kept.try_get(&path, key, || {
                runs += 1;
                Ok::<usize, ()>(runs)
            })
            .unwrap()
        };
        assert_eq!(ask("a"), 1);
        assert_eq!(ask("a"), 2, "no file, nothing kept");
        std::fs::write(&path, "{}").unwrap();
        assert_eq!(ask("a"), 3);
        assert_eq!(ask("a"), 3);
        assert_eq!(ask("b"), 4);
        let other = dir.join("new.json");
        std::fs::write(&other, "{}").unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert_eq!(ask("a"), 5);
        assert_eq!(ask("b"), 6);
    }

    #[test]
    fn failed_work_is_never_kept() {
        let dir = ide_core::testing::scratch("by-stamp-failed");
        let path = dir.join("trust.json");
        std::fs::write(&path, "{}").unwrap();
        let kept: ByStamp<(), usize> = ByStamp::new();
        assert_eq!(kept.try_get(&path, (), || Err::<usize, ()>(())), Err(()));
        assert_eq!(kept.try_get(&path, (), || Ok::<usize, ()>(1)), Ok(1));
        assert_eq!(kept.try_get(&path, (), || Err::<usize, ()>(())), Ok(1));
    }
}
