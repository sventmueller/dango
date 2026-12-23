use ide_agent_host::parking::{PARK_AFTER, Quiet};

use crate::probe::TabProbe;

impl TabProbe<'_> {
    /// Runs the usual parking check as if the grace period had elapsed.
    pub fn check_parking_for_selftest(&self) {
        self.tab()
            .parking
            .hidden
            .set(Quiet::since_then(std::time::Instant::now() - PARK_AFTER));
        self.tab().parking.consider(self.tab());
    }

    /// Whether a tab released its Claude process and is ready to resume the session.
    pub fn is_parked_for_selftest(&self) -> bool {
        self.tab().parking.is_parked()
    }
}
