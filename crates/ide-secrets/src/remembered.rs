//! Which accounts keep a secret, remembered so that menus need not ask the keychain each time they open.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use ide_core::{LockIgnoringPoison, LockRepairing};

use crate::{SecretError, SecretStore, Turn};

/// Another store with whether it keeps a secret for each account remembered, so a menu that asks for the keys of every
/// endpoint as it opens asks the keychain, which answers through another process, once per account. The secrets
/// themselves are not kept: each [`get`](SecretStore::get) reads the store. A change made outside the app, as in
/// Keychain Access, shows in [`has`](SecretStore::has) after the next launch.
pub struct Remembered<S> {
    store: S,
    known: Mutex<Known>,
    /// Held across a change and its taking in, so the store and what is remembered see changes in the same order.
    writing: Mutex<()>,
}

#[derive(Default)]
struct Known {
    /// Counts the changes made, so a read that began before one is not taken in.
    changes: u64,
    kept: HashMap<String, bool>,
}

impl Known {
    /// Forgets what is remembered, as a change may have gone half in, and keeps earlier reads from being taken in.
    fn repair(&mut self) {
        self.changes += 1;
        self.kept.clear();
    }
}

impl<S: SecretStore> Remembered<S> {
    pub fn new(store: S) -> Remembered<S> {
        Remembered {
            store,
            known: Mutex::new(Known::default()),
            writing: Mutex::new(()),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock_repairing("remembered secrets", Known::repair)
    }

    fn changes(&self) -> u64 {
        self.known().changes
    }

    /// Takes in what a read that began at change `began` found, unless a change was made since.
    fn learn(&self, account: &str, began: u64, kept: bool) {
        let mut known = self.known();
        if known.changes == began {
            known.kept.insert(account.to_string(), kept);
        }
    }

    /// Takes in a change of `account`: whether it keeps a secret now, or `None` when that is unclear.
    fn changed(&self, account: &str, kept: Option<bool>) {
        let mut known = self.known();
        known.changes += 1;
        match kept {
            Some(kept) => known.kept.insert(account.to_string(), kept),
            None => known.kept.remove(account),
        };
    }
}

impl<S: SecretStore> SecretStore for Remembered<S> {
    fn turn(&self, account: &str) -> Turn<'_> {
        self.store.turn(account)
    }

    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        let began = self.changes();
        let read = self.store.get(account)?;
        self.learn(account, began, read.is_some());
        Ok(read)
    }

    fn has(&self, account: &str) -> Result<bool, SecretError> {
        let began = {
            let known = self.known();
            if let Some(kept) = known.kept.get(account) {
                return Ok(*kept);
            }
            known.changes
        };
        let kept = self.store.has(account)?;
        self.learn(account, began, kept);
        Ok(kept)
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        let _writing = self.writing.lock_ignoring_poison();
        let unsure = Unsure(self, account);
        let result = self.store.set(account, secret);
        #[expect(clippy::disallowed_methods, reason = "only a panic of the store needs the drop")]
        std::mem::forget(unsure);
        self.changed(account, result.is_ok().then_some(true));
        result
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        let _writing = self.writing.lock_ignoring_poison();
        let unsure = Unsure(self, account);
        let result = self.store.delete(account);
        #[expect(clippy::disallowed_methods, reason = "only a panic of the store needs the drop")]
        std::mem::forget(unsure);
        self.changed(account, result.is_ok().then_some(false));
        result
    }
}

/// Forgets whether an account keeps a secret when the store panics while changing it.
struct Unsure<'a, S: SecretStore>(&'a Remembered<S>, &'a str);

impl<S: SecretStore> Drop for Unsure<'_, S> {
    fn drop(&mut self) {
        self.0.changed(self.1, None);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Arc, Barrier};
    use std::time::Duration;

    use super::*;
    use crate::{Memory, NotReady};

    /// A simulated keychain that counts its reads and can hold the answer of one read back after taking it.
    #[derive(Default)]
    struct Simulated {
        memory: Memory,
        reads: AtomicUsize,
        gate: Mutex<Option<Gate>>,
        panic_after_set: AtomicBool,
    }

    struct Gate {
        taken: Sender<()>,
        release: Receiver<()>,
    }

    impl Simulated {
        /// Holds back the next read once it took its answer: `taken` hears of that, `release` lets it return.
        fn hold_next_read(&self) -> (Receiver<()>, Sender<()>) {
            let (taken, heard) = channel();
            let (release, released) = channel();
            *self.gate.lock_ignoring_poison() = Some(Gate {
                taken,
                release: released,
            });
            (heard, release)
        }

        fn wait_if_held(&self) {
            let gate = self.gate.lock_ignoring_poison().take();
            if let Some(gate) = gate {
                let _ = gate.taken.send(());
                let _ = gate.release.recv_timeout(Duration::from_secs(10));
            }
        }

        fn reads(&self) -> usize {
            self.reads.load(Ordering::SeqCst)
        }
    }

    impl SecretStore for Simulated {
        fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let read = self.memory.get(account);
            self.wait_if_held();
            read
        }

        fn has(&self, account: &str) -> Result<bool, SecretError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let kept = self.memory.has(account);
            self.wait_if_held();
            kept
        }

        fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
            let set = self.memory.set(account, secret);
            assert!(!self.panic_after_set.load(Ordering::SeqCst), "the keychain panicked");
            set
        }

        fn delete(&self, account: &str) -> Result<(), SecretError> {
            self.memory.delete(account)
        }

        fn turn(&self, account: &str) -> Turn<'_> {
            self.memory.turn(account)
        }
    }

    /// Starts `read` on `store` on a thread of its own, held back after it took its answer, and has `change` made
    /// meanwhile; what the read answered.
    fn read_across<T: Send + 'static>(
        store: &Arc<Remembered<Simulated>>,
        read: impl FnOnce(&Remembered<Simulated>) -> T + Send + 'static,
        change: impl FnOnce(&Remembered<Simulated>),
    ) -> T {
        let (taken, release) = store.store.hold_next_read();
        let reader = {
            let store = Arc::clone(store);
            std::thread::spawn(move || read(&store))
        };
        taken.recv_timeout(Duration::from_secs(10)).unwrap();
        change(store);
        release.send(()).unwrap();
        reader.join().unwrap()
    }

    #[test]
    fn availability_is_read_once_and_follows_the_apps_changes() {
        let store = Remembered::new(Simulated::default());
        assert!(!store.has("a").unwrap());
        assert!(!store.has("a").unwrap());
        assert_eq!(store.store.reads(), 1);
        store.set("a", "1").unwrap();
        assert!(store.has("a").unwrap());
        store.delete("a").unwrap();
        assert!(!store.has("a").unwrap());
        assert_eq!(store.store.reads(), 1);
        assert_eq!(
            store.store.memory.get("a").unwrap(),
            None,
            "the change reached the store"
        );
    }

    #[test]
    fn the_secret_itself_is_read_from_the_store_each_time() {
        let store = Remembered::new(Simulated::default());
        store.store.memory.set("a", "1").unwrap();
        assert_eq!(store.get("a").unwrap().as_deref(), Some("1"));
        assert_eq!(store.get("a").unwrap().as_deref(), Some("1"));
        assert_eq!(store.store.reads(), 2);
        assert!(store.has("a").unwrap(), "the read taught availability");
        assert_eq!(store.store.reads(), 2);
    }

    #[test]
    fn a_superseded_read_does_not_undo_a_replace() {
        let store = Arc::new(Remembered::new(Simulated::default()));
        store.store.memory.set("a", "old").unwrap();
        let read = read_across(&store, |s| s.get("a"), |s| s.set("a", "new").unwrap());
        assert_eq!(
            read.unwrap().as_deref(),
            Some("old"),
            "the read began before the replace"
        );
        assert_eq!(store.get("a").unwrap().as_deref(), Some("new"));
        assert!(store.has("a").unwrap());
    }

    #[test]
    fn a_superseded_read_does_not_undo_a_delete() {
        let store = Arc::new(Remembered::new(Simulated::default()));
        store.store.memory.set("a", "old").unwrap();
        let read = read_across(&store, |s| s.get("a"), |s| s.delete("a").unwrap());
        assert_eq!(read.unwrap().as_deref(), Some("old"));
        let reads = store.store.reads();
        assert!(!store.has("a").unwrap(), "the late read brought the deleted key back");
        assert_eq!(store.store.reads(), reads, "the delete was remembered");
        assert_eq!(store.get("a").unwrap(), None);
    }

    #[test]
    fn a_superseded_availability_check_does_not_undo_a_delete_or_a_replace() {
        let store = Arc::new(Remembered::new(Simulated::default()));
        store.store.memory.set("a", "old").unwrap();
        let had = read_across(&store, |s| s.has("a"), |s| s.delete("a").unwrap());
        assert!(had.unwrap());
        assert!(!store.has("a").unwrap());
        let had = read_across(&store, |s| s.has("b"), |s| s.set("b", "new").unwrap());
        assert!(!had.unwrap());
        assert!(store.has("b").unwrap());
    }

    #[test]
    fn concurrent_changes_leave_what_the_store_keeps_remembered() {
        let store = Arc::new(Remembered::new(Simulated::default()));
        let start = Arc::new(Barrier::new(8));
        let threads: Vec<_> = (0..8)
            .map(|n| {
                let (store, start) = (Arc::clone(&store), Arc::clone(&start));
                std::thread::spawn(move || {
                    start.wait();
                    for _ in 0..50 {
                        if n % 2 == 0 {
                            store.set("a", "key").unwrap();
                        } else {
                            store.delete("a").unwrap();
                        }
                        let _ = store.has("a");
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let kept = store.store.memory.get("a").unwrap().is_some();
        assert_eq!(store.has("a").unwrap(), kept);
    }

    #[test]
    fn a_remembered_store_that_refuses_is_asked_again() {
        let store = Remembered::new(NotReady);
        assert!(store.has("a").is_err());
        assert!(store.set("a", "1").is_err());
        assert!(store.has("a").is_err(), "nothing was remembered");
        assert!(store.get("a").is_err());
    }

    #[test]
    fn a_store_that_panics_halfway_through_a_change_leaves_nothing_stale_remembered() {
        let store = Arc::new(Remembered::new(Simulated::default()));
        assert!(!store.has("a").unwrap());
        store.store.panic_after_set.store(true, Ordering::SeqCst);
        let held = Arc::clone(&store);
        assert!(std::thread::spawn(move || held.set("a", "1")).join().is_err());
        store.store.panic_after_set.store(false, Ordering::SeqCst);
        assert!(store.has("a").unwrap(), "the keychain is asked again");
    }
}
