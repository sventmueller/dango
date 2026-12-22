//! The modes of Plan+ (E27): Claude plans in its own plan mode while the tab allows every permission request itself.

use ide_thread::Thread;

pub use ide_session::modes::PLAN_PLUS;
/// The CLI's plan mode.
pub const PLAN: &str = "plan";

/// The mode the CLI runs in for the mode `picked` in the composer.
pub fn wire(picked: &str) -> &str {
    if picked == PLAN_PLUS { PLAN } else { picked }
}

/// Whether the tab runs Plan+ now: picked, and the CLI still plans.
pub fn active(picked: &str, thread: &Thread) -> bool {
    picked == PLAN_PLUS && thread.mode().is_none_or(|mode| mode == PLAN)
}
