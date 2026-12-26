//! The self-test's hooks of `usage.rs`.

use ide_session::UsageWindow;

/// Takes `report` as the latest answer to `get_usage`, as the self-test hands one over without a session.
pub fn inject(report: Vec<UsageWindow>) {
    let state = crate::host::state();
    state.usage.learn(ide_session::accounts::OWN, Some(report));
    for tab in super::super::all(&state) {
        tab.refresh();
    }
}
