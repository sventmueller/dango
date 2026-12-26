//! The self-test's hooks of `publish.rs`.

use super::*;

/// Carries out publishing's `effect` for the folder `root`, as a step of its factory would ask for it.
pub fn publish_now(leitstand: &Leitstand, cx: &dyn crate::Host, root: &Path, effect: ide_factory::Effect) {
    leitstand.effect(cx, root, effect);
}
