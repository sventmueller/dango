//! The login shell's environment (E10), which the work of orders waits for.

use std::time::Duration;

use crate::LoginHost;

/// How long a job waits for the login shell's environment, read once at launch.
pub(super) const ENVIRONMENT_WAIT: Duration = Duration::from_secs(15);

/// The login shell's environment, waited for.
pub(super) fn login(services: &dyn LoginHost) -> Vec<(String, String)> {
    services
        .wait_login(ENVIRONMENT_WAIT)
        .map(<[_]>::to_vec)
        .unwrap_or_default()
}
