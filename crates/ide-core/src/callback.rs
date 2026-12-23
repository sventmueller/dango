//! Which callback from the system the main thread runs, recorded by `guarded(..)` for whoever watches the main thread
//! for hangs (E355).

use std::panic::Location;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, OnceLock};

/// Where a callback the app runs from the system was entered, as `guarded(..)` was called.
pub type Action = &'static Location<'static>;

/// The callbacks of one thread, which that thread writes and any other reads.
#[derive(Debug, Default)]
pub struct Callbacks {
    /// The innermost callback that runs now.
    open: AtomicPtr<Location<'static>>,
    /// The callback entered last since [`Callbacks::take_last`], which stays after it returned.
    last: AtomicPtr<Location<'static>>,
}

impl Callbacks {
    /// Records that the callback at `at` runs until the answer drops.
    pub fn enter(&self, at: Action) -> Entered<'_> {
        let pointer = std::ptr::from_ref(at).cast_mut();
        self.last.store(pointer, Ordering::Relaxed);
        Entered {
            callbacks: self,
            before: self.open.swap(pointer, Ordering::Relaxed),
        }
    }

    /// The callback that runs, or else the one entered last.
    pub fn current(&self) -> Option<Action> {
        action(self.open.load(Ordering::Relaxed)).or_else(|| action(self.last.load(Ordering::Relaxed)))
    }

    /// The callback entered last, which is forgotten.
    pub fn take_last(&self) -> Option<Action> {
        action(self.last.swap(null_mut(), Ordering::Relaxed))
    }
}

fn action(pointer: *mut Location<'static>) -> Option<Action> {
    // SAFETY: `enter` stores only pointers made from `&'static Location<'static>`; all others are null.
    unsafe { pointer.cast_const().as_ref() }
}

/// A callback that runs until this drops.
#[derive(Debug)]
#[must_use = "the callback counts as ended once this drops"]
pub struct Entered<'a> {
    callbacks: &'a Callbacks,
    before: *mut Location<'static>,
}

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        self.callbacks.open.store(self.before, Ordering::Relaxed);
    }
}

static INSTALLED: OnceLock<Arc<Callbacks>> = OnceLock::new();

/// Makes `callbacks` the ones `guarded(..)` records the main thread in; the first installation wins.
pub fn install(callbacks: Arc<Callbacks>) {
    let _ = INSTALLED.set(callbacks);
}

/// Records the main thread's callback at `at` in the installed callbacks, if there are any.
#[cfg(target_vendor = "apple")]
pub(crate) fn enter_installed(at: Action) -> Option<Entered<'static>> {
    INSTALLED.get().map(|callbacks| callbacks.enter(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_callback_is_named_and_else_the_last_one() {
        let callbacks = Callbacks::default();
        let (outer, inner) = (here(), here());
        let entered = callbacks.enter(outer);
        drop(callbacks.enter(inner));
        assert_eq!(callbacks.current(), Some(outer), "the inner one returned");
        drop(entered);
        assert_eq!(callbacks.current(), Some(inner), "the last one entered stays");
        assert_eq!(callbacks.take_last(), Some(inner));
        assert_eq!(callbacks.current(), None);
    }

    #[track_caller]
    fn here() -> Action {
        Location::caller()
    }
}
