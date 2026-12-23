//! The servers the user removed, whose records in iCloud are still to go.

use ide_core::settings::{State, StateKey};

/// Their names.
pub const REMOVED: StateKey<Vec<String>> = StateKey::new("iphoneServersRemoved", Vec::new);

/// Keeps what `change` makes of the removed servers whose records are still to go, also over a restart.
pub fn change_removed(state: &mut State, change: impl FnOnce(&mut Vec<String>)) {
    let before = state.get(&REMOVED);
    let mut names = before.clone();
    change(&mut names);
    if names != before
        && let Err(error) = state.set(&REMOVED, &names)
    {
        ide_core::diag::report("keeping which servers no iPhone is handed", error);
    }
}
