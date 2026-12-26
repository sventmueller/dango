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
    *AT.get_or_init(|| moment(&std::env::var(VARIABLE).ok()?))
}

/// The moment `value` of the variable names, in nanoseconds since the Unix epoch.
fn moment(value: &str) -> Option<u128> {
    value.trim().parse().ok()
}

/// Prints how long after the launch the app reached `stage`, if the launcher asked for it.
pub fn mark(stage: &str) {
    let Some(at) = launched() else { return };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    eprintln!("{}", line(stage, at, now));
}

/// The line that says `stage` was reached at `now`, `at` being the launch, both in nanoseconds since the epoch.
fn line(stage: &str, at: u128, now: u128) -> String {
    let elapsed = Duration::from_nanos(u64::try_from(now.saturating_sub(at)).unwrap_or(u64::MAX));
    format!("startup {stage} {:.1}", elapsed.as_secs_f64() * 1000.0)
}

/// `mark`, the first time `once` is passed only.
pub fn mark_once(once: &AtomicBool, stage: &str) {
    if launched().is_some() && !once.swap(true, Ordering::Relaxed) {
        mark(stage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launchers_moment_is_read_in_nanoseconds() {
        assert_eq!(moment(" 1700000000123456789\n"), Some(1_700_000_000_123_456_789));
        assert_eq!(moment("soon"), None);
        assert_eq!(moment(""), None);
    }

    #[test]
    fn a_stage_says_the_milliseconds_since_the_launch() {
        assert_eq!(line("window", 1_000_000_000, 1_012_345_678), "startup window 12.3");
        assert_eq!(
            line("menu", 5, 1),
            "startup menu 0.0",
            "a clock that went back says no time"
        );
    }

    #[test]
    fn without_the_launchers_moment_nothing_is_marked() {
        if launched().is_some() {
            eprintln!("skipped: {VARIABLE} is set where the tests run");
            return;
        }
        let once = AtomicBool::new(false);
        mark("first");
        mark_once(&once, "first");
        assert!(
            !once.load(Ordering::Relaxed),
            "the stage stays unmarked for a later launch that asks"
        );
    }
}
