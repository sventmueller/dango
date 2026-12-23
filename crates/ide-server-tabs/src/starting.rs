use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;

/// The tabs whose start or close runs, each held while it does, so a second start of the same tab, as a prompt from
/// the iPhone while the tab's opening still starts its agent, waits and joins it rather than starting another, and a
/// close waits for a start to end and then ends what it started (C13).
#[derive(Default)]
pub struct Starting(Mutex<HashMap<String, Arc<Mutex<()>>>>);

impl Starting {
    /// The lock of tab `id`'s start and close.
    pub fn of(&self, id: &str) -> Arc<Mutex<()>> {
        let mut starting = self.0.lock_repairing("the tabs that start", |_| {});
        Arc::clone(starting.entry(id.to_owned()).or_default())
    }

    /// Forgets tab `id`, which was closed.
    pub fn forget(&self, id: &str) {
        self.0.lock_repairing("the tabs that start", |_| {}).remove(id);
    }
}
