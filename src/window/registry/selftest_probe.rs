//! The self-test's hooks of `registry.rs`.

use super::*;

pub(crate) fn open_windows() -> Vec<Retained<WindowController>> {
    crate::context::app().windows().all()
}
