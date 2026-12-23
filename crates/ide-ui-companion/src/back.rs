//! The way back to the app's state on the main thread.

use std::rc::Rc;
use std::time::Duration;

use ide_core::main_thread::{main_after, main_soon};

use crate::host;
use crate::state::State;

/// The app's state of the link, on the main thread.
pub(crate) fn state() -> Rc<State> {
    host::state_host().state()
}

/// Runs `then` on the main thread with the app's state.
pub(crate) fn on_main(then: impl FnOnce(&State) + Send + 'static) {
    main_soon(move || then(&state()));
}

/// The way back to the app's state from a worker thread's answer, which carries no objects (E97).
#[derive(Clone, Copy)]
pub(crate) struct Back;

impl Back {
    /// Runs `then` with the app's state; on the main thread.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "callers treat a state that is gone like the app's own Back"
    )]
    pub(crate) fn with<R>(self, then: impl FnOnce(&State) -> R) -> Option<R> {
        Some(then(&state()))
    }
}

impl State {
    pub(crate) fn back(&self) -> Back {
        Back
    }
}

/// Runs `then` on the main thread after `wait`, without a timer when it is zero.
pub(crate) fn soon_or_after(wait: Duration, then: impl FnOnce() + Send + 'static) {
    if wait.is_zero() {
        main_soon(then);
    } else {
        main_after(wait, then);
    }
}

pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), ide_core::explain::Explained> {
    ide_ui_common::util::spawn(name, work)
}
