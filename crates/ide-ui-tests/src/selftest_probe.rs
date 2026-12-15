//! The self-test's hooks of `lib.rs`.

use super::*;

pub fn panel_of(state: &State, window: Workspace) -> Option<Retained<TestsPanel>> {
    of(state, window)
}
