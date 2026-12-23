//! The process picker's open question: what happens with the process the user picks.

use std::cell::RefCell;

/// What happens with the process the user picks, while the sheet or its list is on the way; `P` is the panel it is
/// for.
pub(crate) struct Picking<P>(RefCell<Option<Pick<P>>>);

type Pick<P> = Box<dyn FnOnce(&P, u32)>;

impl<P> Default for Picking<P> {
    fn default() -> Picking<P> {
        Picking(RefCell::default())
    }
}

impl<P> Picking<P> {
    /// `then` gets the process, in place of what an earlier question waited for.
    pub(crate) fn wait(&self, then: impl FnOnce(&P, u32) + 'static) {
        *self.0.borrow_mut() = Some(Box::new(then));
    }

    pub(crate) fn take(&self) -> Option<Pick<P>> {
        self.0.borrow_mut().take()
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn is_waiting(&self) -> bool {
        self.0.borrow().is_some()
    }
}
