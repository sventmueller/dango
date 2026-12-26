//! The self-test's hooks of `enlarge.rs`.

use super::*;

/// The size the open picture takes, for the self-test.
pub fn shown(state: &State) -> Option<NSSize> {
    let shade = state.enlarged_picture.shown.borrow().as_ref()?.shade.clone();
    let shade = shade.downcast::<Shade>().ok()?;
    // SAFETY: Asking for the superview only reads.
    unsafe { shade.superview() }?.layoutSubtreeIfNeeded();
    Some(shade.ivars().picture.frame().size)
}
