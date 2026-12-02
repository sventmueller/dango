use super::{Instant, PARK_AFTER};
use crate::tab_probe::Probe;

impl Probe<'_> {
    /// Runs the usual parking check as if the grace period had elapsed.
    pub fn check_parking_for_selftest(&self) {
        self.tab().parking.hidden_since.set(Some(Instant::now() - PARK_AFTER));
        self.tab().parking.consider(self.tab());
    }

    /// Whether a tab released its Claude process and is ready to resume the session.
    pub fn is_parked_for_selftest(&self) -> bool {
        self.tab().parking.is_parked()
    }
}
