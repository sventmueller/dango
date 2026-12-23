//! Locks and waits whose value is taken whether or not a thread panicked while holding it.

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
