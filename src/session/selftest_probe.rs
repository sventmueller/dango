//! The self-test's hooks of `session.rs`.

use super::*;

/// What the record holds now, for the self-test.
pub(crate) fn recorded_windows() -> Vec<WindowRecord> {
    stored::load(&mut State::load_user())
}

/// Takes back that the app quits, after a self-test acted as if it did.
pub(crate) fn not_quitting(cx: &AppContext) {
    cx.session().quitting.set(false);
}
