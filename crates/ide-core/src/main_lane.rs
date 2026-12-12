//! The main thread of a process without one, such as the Linux server (docs/phase-22.md): one worker thread runs what
//! the code shared with the Mac app hands to "the main thread", one job after the other, as AppKit's main queue would.

use std::time::Duration;

use crate::lane::{Lane, contained};

/// The one thread that stands in for the main thread.
static MAIN: Lane = Lane::new("ide-main", 1, 65_536);

/// What a callback does, with `fallback` if a bug in it panics.
pub fn guarded<R>(fallback: R, f: impl FnOnce() -> R) -> R {
    contained(f).unwrap_or(fallback)
}

/// Runs `f` on the stand-in main thread when its turn comes.
pub fn main_soon(f: impl FnOnce() + Send + 'static) {
    if MAIN
        .try_run(move || {
            let _ = contained(f);
        })
        .is_err()
    {
        crate::diag::report(
            "main lane",
            "a job was dropped because the main lane was full or stopped",
        );
    }
}

/// `main_soon` after `delay`.
pub fn main_after(delay: Duration, f: impl FnOnce() + Send + 'static) {
    crate::timer::after(delay, move || main_soon(f));
}
