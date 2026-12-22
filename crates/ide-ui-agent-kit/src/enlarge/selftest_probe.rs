//! The self-test's hooks of `enlarge.rs`.

use super::*;

fn with_shown<R>(f: impl FnOnce(&RefCell<Option<Retained<Shade>>>) -> R) -> R {
    f(&crate::host::host().state().enlarged_picture.shown)
}

/// The size the open picture takes, for the self-test.
pub fn shown() -> Option<NSSize> {
    with_shown(|shown| {
        let shade = shown.borrow().clone()?;
        // SAFETY: Asking for the superview only reads.
        unsafe { shade.superview() }?.layoutSubtreeIfNeeded();
        Some(shade.ivars().picture.frame().size)
    })
}
