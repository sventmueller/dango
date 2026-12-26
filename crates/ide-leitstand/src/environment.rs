//! The login shell's environment (E10), which the work of orders waits for.

use std::time::Duration;

use crate::LoginHost;

/// How long a job waits for the login shell's environment, read once at launch.
pub(super) const ENVIRONMENT_WAIT: Duration = Duration::from_secs(15);

/// The login shell's environment, waited for; none where it stays unknown, so what needs a tool then says it is missing.
pub(super) fn login(services: &dyn LoginHost) -> Vec<(String, String)> {
    services
        .wait_login(ENVIRONMENT_WAIT)
        .map_or_else(unknown, <[_]>::to_vec)
}

/// No environment, as the login shell's did not become known in time.
pub(super) fn unknown<T: Default>() -> T {
    ide_core::diag::report(
        "reading the login shell's environment for orders",
        "it is not known yet",
    );
    T::default()
}
