//! Ctrl-C ends a task through its normal path, so the programs it started end with it and what it changed comes back:
//! the instances and defaults of a comparison, the process group of a test run.

use std::sync::atomic::{AtomicBool, Ordering};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

const SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];

extern "C" fn on_signal(_signal: libc::c_int) {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

/// Catches SIGINT, SIGTERM and SIGHUP instead of ending at once.
pub(crate) fn install() {
    INTERRUPTED.store(false, Ordering::SeqCst);
    let handler = on_signal as extern "C" fn(libc::c_int);
    for signal in SIGNALS {
        // SAFETY: the handler only stores into an atomic, which is async-signal-safe.
        unsafe { libc::signal(signal, handler as libc::sighandler_t) };
    }
}

/// Lets the signals `install` caught end the process again.
pub(crate) fn restore() {
    for signal in SIGNALS {
        // SAFETY: the default disposition is always valid to set.
        unsafe { libc::signal(signal, libc::SIG_DFL) };
    }
}

/// An error once a signal asked the task to end.
pub(crate) fn check() -> Result<(), String> {
    if INTERRUPTED.load(Ordering::SeqCst) {
        Err("interrupted".into())
    } else {
        Ok(())
    }
}

/// Sleeps for `duration` in short steps, ending early with an error on a signal.
pub(crate) fn sleep(duration: std::time::Duration) -> Result<(), String> {
    let end = std::time::Instant::now() + duration;
    loop {
        check()?;
        let left = end.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(std::time::Duration::from_millis(20)));
    }
}
