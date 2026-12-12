//! What the snapshot shows of a folder that takes a while to read, such as its Git line, kept for a while so that a
//! snapshot every few seconds does not read it each time.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;

/// The values by folder, each with the time it was read.
pub(crate) struct Fresh<T> {
    kept: Mutex<HashMap<PathBuf, (Instant, Option<T>)>>,
    for_how_long: Duration,
}

impl<T: Clone> Default for Fresh<T> {
    fn default() -> Self {
        Fresh::new(Duration::from_secs(10))
    }
}

impl<T: Clone> Fresh<T> {
    pub(crate) fn new(for_how_long: Duration) -> Fresh<T> {
        Fresh {
            kept: Mutex::new(HashMap::new()),
            for_how_long,
        }
    }

    /// The value of `folder`, read with `read` when there is none younger than the time it is kept.
    pub(crate) fn get(&self, folder: &Path, read: impl FnOnce() -> Option<T>) -> Option<T> {
        if let Some((at, value)) = self.kept.lock_ignoring_poison().get(folder)
            && at.elapsed() < self.for_how_long
        {
            return value.clone();
        }
        let value = read();
        let mut kept = self.kept.lock_ignoring_poison();
        kept.retain(|_, (at, _)| at.elapsed() < self.for_how_long * 6);
        kept.insert(folder.to_path_buf(), (Instant::now(), value.clone()));
        value
    }

    /// Forgets the value of `folder`, as after a commit changed it.
    pub(crate) fn forget(&self, folder: &Path) {
        self.kept.lock_ignoring_poison().remove(folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_read_again_once_it_is_older_than_it_is_kept() {
        let fresh = Fresh::new(Duration::from_millis(50));
        let folder = Path::new("/w");
        assert_eq!(fresh.get(folder, || Some(1)), Some(1));
        assert_eq!(fresh.get(folder, || Some(2)), Some(1));
        fresh.forget(folder);
        assert_eq!(fresh.get(folder, || Some(3)), Some(3));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(fresh.get(folder, || None), None);
    }
}
