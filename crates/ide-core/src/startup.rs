//! Where the time of the app's start goes: with `TERM_TRACE_START` holding the moment the launcher started the app,
//! in nanoseconds since the Unix epoch, each stage prints to standard error how many milliseconds after that moment
//! the app reached it. Without the variable a mark costs one lookup of a value read once.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The variable the launcher sets to the moment it started the app.
pub const VARIABLE: &str = "TERM_TRACE_START";

fn launched() -> Option<u128> {
    static AT: OnceLock<Option<u128>> = OnceLock::new();
    *AT.get_or_init(|| std::env::var(VARIABLE).ok()?.trim().parse().ok())
}

/// Prints how long after the launch the app reached `stage`, if the launcher asked for it.
pub fn mark(stage: &str) {
    let Some(at) = launched() else { return };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let elapsed = Duration::from_nanos(u64::try_from(now.saturating_sub(at)).unwrap_or(u64::MAX));
    eprintln!("startup {stage} {:.1}", elapsed.as_secs_f64() * 1000.0);
}

/// `mark`, the first time `once` is passed only.
pub fn mark_once(once: &AtomicBool, stage: &str) {
    if launched().is_some() && !once.swap(true, Ordering::Relaxed) {
        mark(stage);
    }
}
