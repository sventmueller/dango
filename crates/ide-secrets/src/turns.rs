//! One turn at a time per account, for a change that depends on what is kept.

use std::collections::HashSet;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use ide_core::LockRepairing;

/// The accounts somebody has the turn of now.
#[derive(Default)]
pub struct Turns {
    taken: Mutex<HashSet<String>>,
    given_back: Condvar,
}

/// The turn of one account, given back when dropped.
pub struct Turn<'a> {
    taken: Option<(&'a Turns, String)>,
}

impl Turn<'_> {
    /// The turn in a store that keeps nothing.
    pub(crate) fn of_nothing() -> Turn<'static> {
        Turn { taken: None }
    }
}

impl Turns {
    /// Each change under the lock is one operation on the set, so a panic leaves nothing to repair.
    fn lock(&self) -> MutexGuard<'_, HashSet<String>> {
        self.taken.lock_repairing("the turns of the secrets", |_| {})
    }

    /// The turn of `account`, once nobody else has it; a thread that has it already would wait for itself.
    pub fn take(&self, account: &str) -> Turn<'_> {
        let mut taken = (self.given_back)
            .wait_while(self.lock(), |taken| taken.contains(account))
            .unwrap_or_else(PoisonError::into_inner);
        taken.insert(account.to_string());
        Turn {
            taken: Some((self, account.to_string())),
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if let Some((turns, account)) = &self.taken {
            turns.lock().remove(account);
            turns.given_back.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Memory, SecretStore};

    #[test]
    fn changes_that_read_before_they_write_lose_nothing() {
        let store = Memory::default();
        store.set("a", "0").unwrap();
        let _other = store.turn("b");
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    start.wait();
                    for _ in 0..50 {
                        let _turn = store.turn("a");
                        let count: u32 = store.get("a").unwrap().unwrap().parse().unwrap();
                        store.set("a", &(count + 1).to_string()).unwrap();
                    }
                });
            }
        });
        assert_eq!(store.get("a").unwrap().as_deref(), Some("400"));
    }
}
