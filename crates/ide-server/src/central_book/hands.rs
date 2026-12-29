//! Who changes something of the central workspace right now, so that nothing is under way any more when it moves.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use ide_core::{IgnoringPoison, LockRepairing};

use super::Central;

#[derive(Default)]
pub(super) struct Hands {
    lent: Mutex<usize>,
    let_go: Condvar,
}

/// Held as long as something is changed.
pub(crate) struct Hand(Arc<Central>);

impl Drop for Hand {
    fn drop(&mut self) {
        let hands = &self.0.hands;
        *hands.lent() -= 1;
        hands.let_go.notify_all();
    }
}

impl Hands {
    fn lent(&self) -> MutexGuard<'_, usize> {
        self.lent
            .lock_repairing("who changes something of the central workspace", |_| {})
    }

    pub(super) fn lend(&self, central: &Arc<Central>) -> Hand {
        *self.lent() += 1;
        Hand(Arc::clone(central))
    }

    pub(super) fn wait(&self, limit: Duration) -> bool {
        let waited = self.let_go.wait_timeout_while(self.lent(), limit, |lent| *lent > 0);
        *waited.ignoring_poison().0 == 0
    }
}
