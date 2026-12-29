//! Keeps orders that could read the whole home folder apart from secrets that are about to lie there in files.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ide_core::LockRepairing;

/// How long an order let in may take until the factory names it among the running ones.
const STARTS: Duration = Duration::from_secs(30);

/// Either secrets are about to be kept or such an order starts, never both.
#[derive(Default)]
pub(crate) struct Keeping(Mutex<State>);

#[derive(Default)]
struct State {
    under_way: usize,
    /// Counts what was ever under way, so that whoever looked in between notices.
    begun: u64,
    let_in: Option<Instant>,
}

/// Secrets about to be kept, until it is dropped.
pub(crate) struct Reserved<'a>(&'a Keeping);

impl Drop for Reserved<'_> {
    fn drop(&mut self) {
        self.0.state().under_way -= 1;
    }
}

impl Keeping {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock_repairing("which secrets are about to be kept", |_| {})
    }

    pub(crate) fn reserve(&self) -> Reserved<'_> {
        let mut state = self.state();
        state.under_way += 1;
        state.begun += 1;
        Reserved(self)
    }

    /// Whether an order may just have started that the factory does not name yet.
    pub(crate) fn let_in_lately(&self) -> bool {
        self.state().let_in.is_some_and(|at| at.elapsed() < STARTS)
    }

    /// Whether an order may start that could read every file; `exposed` says whether secrets lie there already.
    pub(crate) fn lets_in(&self, exposed: &dyn Fn() -> bool) -> bool {
        loop {
            let before = {
                let state = self.state();
                if state.under_way > 0 {
                    return false;
                }
                state.begun
            };
            if exposed() {
                return false;
            }
            let mut state = self.state();
            // What was kept meanwhile may lie where `exposed` had looked before.
            if state.begun == before {
                state.let_in = Some(Instant::now());
                return true;
            }
        }
    }
}
