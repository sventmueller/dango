//! The way back to a value of the main thread from work on another one.

use std::cell::OnceCell;
use std::ops::Deref;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use dispatch2::MainThreadBound;
use objc2::MainThreadMarker;

use crate::util::main_soon;

/// The way back to a `T` that lives on the main thread, such as a crate's state: work carries it instead of looking the
/// value up when its answer arrives.
pub struct Back<T: 'static>(Arc<Bound<T>>);

/// A reference that is let go of on the main thread without another thread waiting for it.
struct Bound<T: 'static>(Option<MainThreadBound<Weak<T>>>);

impl<T: 'static> Drop for Bound<T> {
    fn drop(&mut self) {
        if MainThreadMarker::new().is_none()
            && let Some(kept) = self.0.take()
        {
            main_soon(move || drop(kept));
        }
    }
}

impl<T: 'static> Clone for Back<T> {
    fn clone(&self) -> Back<T> {
        Back(Arc::clone(&self.0))
    }
}

impl<T: 'static> Back<T> {
    pub fn new(to: &Rc<T>, mtm: MainThreadMarker) -> Back<T> {
        Back(Arc::new(Bound(Some(MainThreadBound::new(Rc::downgrade(to), mtm)))))
    }

    /// Runs `f` with the value while it lives; on another thread it does nothing and is reported as the caller's bug.
    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&Rc<T>) -> R) -> Option<R> {
        let mtm = ide_core::main_thread::marker()?;
        let value = self.0.0.as_ref()?.get(mtm).upgrade()?;
        Some(f(&value))
    }
}

/// Where a `T` keeps the way back to itself, so that the last [`Back`] goes with the value on the main thread.
pub struct Home<T: 'static>(OnceCell<Back<T>>);

impl<T: 'static> Default for Home<T> {
    fn default() -> Home<T> {
        Home(OnceCell::new())
    }
}

impl<T: 'static> Home<T> {
    /// The way back to `me`, the value that holds this.
    pub fn back(&self, me: &Rc<T>, mtm: MainThreadMarker) -> Back<T> {
        self.0.get_or_init(|| Back::new(me, mtm)).clone()
    }
}

/// A `T` of the main thread that every clone reaches, and that work on other threads finds again through its [`Way`].
pub struct Shared<T: 'static>(Rc<Held<T>>);

struct Held<T: 'static> {
    value: T,
    home: Home<Held<T>>,
}

impl<T: 'static> Shared<T> {
    pub fn new(value: T) -> Shared<T> {
        Shared(Rc::new(Held {
            value,
            home: Home::default(),
        }))
    }

    /// The way back here, which leads nowhere when it is asked for on another thread than the main one.
    pub fn way(&self) -> Way<T> {
        Way(MainThreadMarker::new().map(|mtm| self.0.home.back(&self.0, mtm)))
    }
}

impl<T: 'static> Clone for Shared<T> {
    fn clone(&self) -> Shared<T> {
        Shared(Rc::clone(&self.0))
    }
}

impl<T: Default + 'static> Default for Shared<T> {
    fn default() -> Shared<T> {
        Shared::new(T::default())
    }
}

impl<T: 'static> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0.value
    }
}

/// The way back to a [`Shared`] value from work on another thread, which does not keep the value alive.
pub struct Way<T: 'static>(Option<Back<Held<T>>>);

impl<T: 'static> Clone for Way<T> {
    fn clone(&self) -> Way<T> {
        Way(self.0.clone())
    }
}

impl<T: 'static> Way<T> {
    /// Runs `f` with the value while it lives; only on the main thread.
    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&Shared<T>) -> R) -> Option<R> {
        self.0.as_ref()?.with(|held| f(&Shared(Rc::clone(held))))
    }

    /// Has the main thread run `work` with the value when its turn comes, if it lives then.
    pub fn soon(&self, work: impl FnOnce(&Shared<T>) + Send + 'static) {
        let way = self.clone();
        main_soon(move || {
            way.with(work);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_the_main_thread_the_value_is_out_of_reach() {
        // SAFETY: Nothing here touches AppKit, and the leaked clone keeps the value from being dropped.
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        let value = Rc::new(7);
        let back = Back::new(&value, mtm);
        let _: &Back<i32> = Box::leak(Box::new(back.clone()));
        assert_eq!(back.with(|value| **value), None);
    }

    #[test]
    fn every_clone_of_a_shared_value_is_the_same_one() {
        let one = Shared::<std::cell::Cell<i32>>::default();
        one.clone().set(3);
        assert_eq!(one.get(), 3);
        assert_eq!(
            one.way().with(|value| value.get()),
            None,
            "no way leads here from a test's thread"
        );
    }
}
