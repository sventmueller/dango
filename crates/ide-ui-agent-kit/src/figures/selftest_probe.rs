//! The self-test's hooks of `figures.rs`.

use super::*;

pub fn asked_for(state: &crate::State, key: &Key) -> bool {
    let asked = state.figures.asked.borrow();
    asked.as_ref().is_some_and(|asked| asked.keys.contains(key))
}
