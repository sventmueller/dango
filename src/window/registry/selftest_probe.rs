//! The self-test's hooks of `registry.rs`.

use super::*;

pub(crate) fn open_windows() -> Vec<Retained<WindowController>> {
    crate::window::app().windows().all()
}
