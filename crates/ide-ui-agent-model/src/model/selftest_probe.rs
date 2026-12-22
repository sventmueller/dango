//! The self-test's hooks of `model.rs`.

use ide_thread::{Change, Thread};

use super::State;

/// Plays recorded lines into the replay `state` runs; what they changed, with the thread as it is then.
pub fn feed(state: &mut State, lines: &str) -> (Vec<Change>, Option<std::sync::Arc<Thread>>) {
    crate::source::selftest_probe::feed(&mut state.run.source, lines)
}

/// Takes every change `state` asked for as confirmed, for a recording that answers no control request.
pub fn confirm_asked(state: &mut State) {
    state.confirm_asked();
}
