//! A flag that is up while a guard lives.

use std::cell::Cell;

/// Keeps a flag up and puts it back to what it was once dropped, also when a panic unwinds past it.
#[must_use = "the flag goes back as soon as the guard drops"]
pub struct Raised<'a>(&'a Cell<bool>, bool);

impl<'a> Raised<'a> {
    pub(crate) fn raise(flag: &'a Cell<bool>) -> Raised<'a> {
        Raised(flag, flag.replace(true))
    }
}

impl Drop for Raised<'_> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}
