//! The self-test's hooks of `publish.rs`.

use super::*;

/// Carries out publishing's `effect` for the folder `root`, as a step of its factory would ask for it.
pub fn publish_now(leitstand: &Leitstand, root: &Path, effect: Effect) {
    leitstand.publish_effect(root, effect);
}
