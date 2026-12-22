//! Which hooks the timeline leaves out: those that ran fine or still run; a failed one shows (E200).

use ide_thread::{Entry, EntryKind};

/// Whether `entry` is a hook that ran fine, which the timeline does not show (E200).
pub fn is_quiet_hook(entry: &Entry) -> bool {
    matches!(
        &entry.kind,
        EntryKind::Notice(ide_thread::Notice::Hook {
            outcome: ide_thread::HookOutcome::Success,
            ..
        })
    )
}

/// Whether `entry` is a hook still running; it gets a row only once it failed, so hooks firing around every tool call
/// do not add and drop a row at the end of the timeline.
pub fn is_running_hook(entry: &Entry) -> bool {
    matches!(
        &entry.kind,
        EntryKind::Notice(ide_thread::Notice::Hook {
            outcome: ide_thread::HookOutcome::Running,
            ..
        })
    )
}

/// Whether the timeline leaves `entry` out as a hook that ran fine or still runs; a failed one shows (E200).
pub fn is_hidden_hook(entry: &Entry) -> bool {
    is_quiet_hook(entry) || is_running_hook(entry)
}
