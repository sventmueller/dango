//! The self-test's hooks of `session.rs`.

use super::*;

/// What the record holds now, for the self-test.
pub(crate) fn recorded() -> Vec<WindowRecord> {
    stored::load(&mut State::load_user())
}
