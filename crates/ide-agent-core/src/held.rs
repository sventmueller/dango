//! The state of a session behind its lock, which is changed together with the thread it fills.

use std::sync::{Arc, Mutex, MutexGuard};

use ide_core::LockRepairing;
use ide_thread::{Change, Thread, Update};

/// The state of a session behind its lock, which holds the thread it fills.
pub trait SessionState: Send {
    fn thread(&self) -> &Arc<Thread>;
    fn thread_mut(&mut self) -> &mut Arc<Thread>;
    /// Restores what a panic halfway through a change under the state lock may have left inconsistent.
    fn repair(&mut self) {
        Arc::make_mut(self.thread_mut()).repair();
    }
}

/// Implements [`SessionState`] for a path's state `$state`, whose thread is its field `thread`.
#[macro_export]
macro_rules! session_state {
    ($state:ty) => {
        impl $crate::SessionState for $state {
            fn thread(&self) -> &::std::sync::Arc<::ide_thread::Thread> {
                &self.thread
            }
            fn thread_mut(&mut self) -> &mut ::std::sync::Arc<::ide_thread::Thread> {
                &mut self.thread
            }
        }
    };
}

type Told = Box<dyn Fn(Vec<Change>) + Send + Sync>;

/// A session's state `S` with its thread behind one lock, and who hears what changed in the thread.
pub struct Held<S> {
    label: &'static str,
    pub(crate) state: Mutex<S>,
    told: Told,
}

impl<S: SessionState> Held<S> {
    /// `label` names the session's path in reports; `told` hears of changes with the lock free, never of none.
    pub fn new(label: &'static str, state: S, told: impl Fn(Vec<Change>) + Send + Sync + 'static) -> Held<S> {
        Held {
            label,
            state: Mutex::new(state),
            told: Box::new(told),
        }
    }

    pub fn state(&self) -> MutexGuard<'_, S> {
        self.state.lock_repairing(self.label, S::repair)
    }

    /// Tells `changes`, unless there are none.
    pub fn tell(&self, changes: Vec<Change>) {
        if !changes.is_empty() {
            (self.told)(changes);
        }
    }

    /// Changes the state as `change` does and applies the updates it returns to the thread under the same lock, so
    /// nobody sees the one without the other; what changed is told once the lock is free. `change` must neither take
    /// the state again nor tell an event.
    pub fn change<R>(&self, change: impl FnOnce(&mut S) -> (Vec<Update>, R)) -> R {
        let (changes, result) = {
            let mut state = self.state();
            let (updates, result) = change(&mut state);
            (applied(&mut *state, updates), result)
        };
        self.tell(changes);
        result
    }

    /// [`Held::change`] for a change that gives nothing back.
    pub fn update(&self, change: impl FnOnce(&mut S) -> Vec<Update>) {
        self.change(|state| (change(state), ()));
    }

    /// [`Held::change`] for a change that may be refused; a refused one must have left the state as it was.
    pub fn try_change<R, F>(&self, change: impl FnOnce(&mut S) -> Result<(Vec<Update>, R), F>) -> Result<R, F> {
        self.change(|state| match change(state) {
            Ok((updates, result)) => (updates, Ok(result)),
            Err(refused) => (Vec::new(), Err(refused)),
        })
    }

    /// The thread as it is now, shared with the session, which copies it before its next change.
    pub fn snapshot(&self) -> Arc<Thread> {
        Arc::clone(self.state().thread())
    }

    /// Reads the thread without copying it.
    pub fn with_thread<R>(&self, read: impl FnOnce(&Thread) -> R) -> R {
        read(self.state().thread())
    }
}

/// Applies `updates` to the thread of `state`; what changed.
pub(crate) fn applied<S: SessionState>(state: &mut S, updates: Vec<Update>) -> Vec<Change> {
    if updates.is_empty() {
        return Vec::new();
    }
    Arc::make_mut(state.thread_mut()).apply_all(updates)
}
