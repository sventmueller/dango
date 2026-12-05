//! Handing the pages that no longer hold anything back to macOS. The allocator otherwise keeps them until the system
//! runs short, so what the app freed after a large release, such as its start, a closed tab or a history packed after
//! a flood of output, would stay in its footprint.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

unsafe extern "C" {
    /// libmalloc: hands the free pages of `zone`, or of every zone when null, back to the system, up to `goal` bytes
    /// or all of them when 0.
    fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
}

/// How long after a large release its pages are handed back, so that what went with it later is gone too.
const SETTLE: Duration = Duration::from_secs(2);

/// Hands the free pages back shortly, once for all calls until then.
pub fn give_back_soon() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::timer::after(SETTLE, || {
        PENDING.store(false, Ordering::Release);
        // SAFETY: A null zone stands for every zone; the call returns only pages that no allocation uses.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    });
}

/// Hands the free pages back at once, after a release whose size the next reading of the footprint should not hold.
pub fn give_back_now() {
    // SAFETY: A null zone stands for every zone; the call returns only pages that no allocation uses.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}
