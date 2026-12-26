//! The way back to the app's state on the main thread.

use std::rc::Rc;
use std::time::Duration;

use ide_core::main_thread::{main_after, main_soon};
use ide_ui_common::back::Back;
use objc2::MainThreadMarker;

use crate::state::State;

/// Runs `then` on the main thread with the state `back` leads to.
pub(crate) fn on_main(back: Back<State>, then: impl FnOnce(&Rc<State>) + Send + 'static) {
    main_soon(move || {
        back.with(then);
    });
}

/// Runs `then` at once with the state `back` leads to; a test, which has no main thread, reaches its scene's.
pub(crate) fn with_state<R>(back: &Back<State>, then: impl FnOnce(&Rc<State>) -> R) -> Option<R> {
    #[cfg(test)]
    if let Some(cx) = crate::testing::state() {
        return Some(then(&cx));
    }
    back.with(then)
}

impl State {
    /// The way back to this state for work that ends on another thread.
    pub(crate) fn back(self: &Rc<Self>) -> Back<State> {
        let back = self.back.get_or_init(|| {
            #[expect(
                clippy::expect_used,
                reason = "the app makes the state on the main thread, which it cannot leave"
            )]
            let mtm = MainThreadMarker::new().expect("the state stays on the main thread");
            Back::new(self, mtm)
        });
        back.clone()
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
