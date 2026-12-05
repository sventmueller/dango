//! Locks that keep working after a thread panicked while holding them, the panic itself being contained and reported
//! where it happened. [`LockIgnoringPoison`] is for data every step under the lock leaves whole, such as one value
//! replaced at once; data kept consistent across several steps, such as a map with its counter or an index beside its
//! entries, takes [`LockRepairing`], whose repair restores that consistency after a panic halfway through.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// A mutex taken whether or not an earlier holder panicked.
pub trait LockIgnoringPoison<T: ?Sized> {
    /// The guard, poisoned or not.
    fn lock_ignoring_poison(&self) -> MutexGuard<'_, T>;
}

impl<T: ?Sized> LockIgnoringPoison<T> for Mutex<T> {
    fn lock_ignoring_poison(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A mutex whose data has an invariant that a panic halfway through a change can break: the first lock after the
/// panic repairs the data, clears the poison and reports it, and later locks find sound data.
pub trait LockRepairing<T: ?Sized> {
    /// The guard; after a panic of an earlier holder, `repair` first restores the invariant and `what`, which names
    /// the data, is reported.
    fn lock_repairing(&self, what: &str, repair: impl FnOnce(&mut T)) -> MutexGuard<'_, T>;

    /// The guard; after a panic of an earlier holder the data starts over as its default, reported as `what`.
    fn lock_or_reset(&self, what: &str) -> MutexGuard<'_, T>
    where
        T: Default + Sized,
    {
        self.lock_repairing(what, |data| *data = T::default())
    }
}

impl<T: ?Sized> LockRepairing<T> for Mutex<T> {
    fn lock_repairing(&self, what: &str, repair: impl FnOnce(&mut T)) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|poisoned| {
            let mut guard = poisoned.into_inner();
            repair(&mut guard);
            self.clear_poison();
            crate::diag::report(what, "repaired after a panic halfway through a change");
            guard
        })
    }
}

/// The value of any other poisonable result — a condition variable's wait, a read or write lock, a mutex taken
/// apart — whether or not it is poisoned.
pub trait IgnoringPoison<T> {
    /// The value, poisoned or not.
    fn ignoring_poison(self) -> T;
}

impl<T> IgnoringPoison<T> for Result<T, PoisonError<T>> {
    fn ignoring_poison(self) -> T {
        self.unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::{Arc, RwLock};

    #[test]
    fn a_poisoned_mutex_still_hands_out_its_value() {
        let shared = Arc::new(Mutex::new(1));
        let held = Arc::clone(&shared);
        let _ = std::thread::spawn(move || {
            let _guard = held.lock();
            panic!("poison it");
        })
        .join();
        assert!(shared.is_poisoned());
        *shared.lock_ignoring_poison() += 1;
        assert_eq!(*shared.lock_ignoring_poison(), 2);
    }

    fn poison<T: Send + 'static>(shared: &Arc<Mutex<T>>, halfway: impl FnOnce(&mut T) + Send + 'static) {
        let held = Arc::clone(shared);
        let _ = std::thread::spawn(move || {
            let mut guard = held.lock().unwrap();
            halfway(&mut guard);
            panic!("poison it");
        })
        .join();
        assert!(shared.is_poisoned());
    }

    #[test]
    fn a_repairing_lock_repairs_once_and_clears_the_poison() {
        let shared = Arc::new(Mutex::new((vec![1, 2], 2_usize)));
        poison(&shared, |(items, _)| items.push(3));
        let repairs = Cell::new(0);
        let fix = |(items, count): &mut (Vec<i32>, usize)| {
            repairs.set(repairs.get() + 1);
            *count = items.len();
        };
        assert_eq!(*shared.lock_repairing("sync test", fix), (vec![1, 2, 3], 3));
        assert!(!shared.is_poisoned());
        shared.lock_repairing("sync test", fix).1 += 1;
        assert_eq!(repairs.get(), 1, "a sound lock is not repaired");
        assert_eq!(shared.lock_repairing("sync test", fix).1, 4);
    }

    #[test]
    fn a_repairing_lock_leaves_sound_data_untouched() {
        let shared = Mutex::new(5);
        *shared.lock_repairing("sync test", |_| panic!("not poisoned")) += 1;
        assert_eq!(*shared.lock_or_reset("sync test"), 6);
    }

    #[test]
    fn a_lock_that_resets_starts_over_after_a_panic() {
        let shared = Arc::new(Mutex::new(vec![1]));
        poison(&shared, |items| items.push(2));
        assert!(shared.lock_or_reset("sync test").is_empty());
        assert!(!shared.is_poisoned());
    }

    #[test]
    fn a_repair_that_panics_leaves_the_lock_poisoned_for_the_next() {
        let shared = Arc::new(Mutex::new(1));
        poison(&shared, |_| {});
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(shared.lock_repairing("sync test", |_| panic!("in the repair")));
        }));
        assert!(failed.is_err());
        assert!(shared.is_poisoned());
        assert_eq!(*shared.lock_repairing("sync test", |value| *value = 7), 7);
    }

    #[test]
    fn a_poisoned_rwlock_still_reads() {
        let shared = Arc::new(RwLock::new(3));
        let held = Arc::clone(&shared);
        let _ = std::thread::spawn(move || {
            let _guard = held.write();
            panic!("poison it");
        })
        .join();
        assert_eq!(*shared.read().ignoring_poison(), 3);
    }
}
