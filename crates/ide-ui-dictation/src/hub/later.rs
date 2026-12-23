//! What the dictations do later: what found the hub in use further up, and notes that end.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use ide_ui_common::util::main_after;

use super::State;

/// How long to wait before looking again whether the hub is free.
pub(super) const IN_USE: Duration = Duration::from_millis(100);

type Due = Box<dyn FnOnce(&State)>;

/// What runs on the state after a delay, by its number.
#[derive(Default)]
pub(super) struct Later {
    waiting: RefCell<HashMap<u64, Due>>,
    count: Cell<u64>,
}

/// Whether the hub is in use further up; `again` then runs later, so that what cannot be asked for twice is not lost.
pub(super) fn in_use(state: &State, again: impl FnOnce(&State) + 'static) -> bool {
    let busy = state.hub.try_borrow_mut().is_err();
    if busy {
        later(state, IN_USE, again);
    }
    busy
}

/// Runs `f` on `state` after `delay`.
pub(super) fn later(state: &State, delay: Duration, f: impl FnOnce(&State) + 'static) {
    let number = state.later.count.get();
    state.later.count.set(number + 1);
    state.later.waiting.borrow_mut().insert(number, Box::new(f));
    main_after(delay, move || {
        let state = super::state();
        let due = state.later.waiting.borrow_mut().remove(&number);
        if let Some(due) = due {
            due(&state);
        }
    });
}
