//! The id each thread was first shown by, under every key it is known by.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ide_core::LockRepairing;

/// How long a name outlives the last snapshot or thread record that used it.
const KEPT: Duration = Duration::from_secs(60 * 60);

/// The ids of the companion's threads, each kept while something uses it.
#[derive(Default)]
pub(crate) struct Names {
    named: Mutex<HashMap<String, (String, Instant)>>,
}

impl Names {
    /// Every change under the lock is a single map operation, so a panic leaves no half-done entry to repair.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, (String, Instant)>> {
        self.named.lock_repairing("the ids of the companion's threads", |_| {})
    }

    /// The id the thread known by `keys` was first shown by; `natural` for one not shown before, which keeps it from
    /// now on. The first key that has a name wins.
    pub(crate) fn sticky(&self, keys: &[String], natural: String) -> String {
        let now = Instant::now();
        let mut named = self.lock();
        named.retain(|_, (_, seen)| now.duration_since(*seen) < KEPT);
        let id = (keys.iter())
            .find_map(|key| named.get(key))
            .map_or(natural, |(id, _)| id.clone());
        for key in keys {
            named.insert(key.clone(), (id.clone(), now));
        }
        id
    }

    /// The keys of the thread first shown as `id`.
    pub(crate) fn keys_of(&self, id: &str) -> Vec<String> {
        let named = self.lock();
        (named.iter())
            .filter(|(_, (named, _))| named == id)
            .map(|(key, _)| key.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_keeps_the_id_it_was_first_shown_by_under_each_of_its_keys() {
        let names = Names::default();
        let (tab, thread) = ("p|client|c-1".to_owned(), "p|thread|t-1".to_owned());
        assert_eq!(names.sticky(std::slice::from_ref(&tab), "p-c1".into()), "p-c1");
        let both = [thread.clone(), tab.clone()];
        assert_eq!(names.sticky(&both, "p-a7".into()), "p-c1", "the session runs now");
        assert_eq!(names.sticky(std::slice::from_ref(&thread), "p-a7".into()), "p-c1");
        let mut keys = names.keys_of("p-c1");
        keys.sort();
        assert_eq!(keys, [tab, thread]);
        assert!(names.keys_of("p-a7").is_empty());
        assert_eq!(names.sticky(&["p|thread|t-2".into()], "p-a8".into()), "p-a8");
    }
}
