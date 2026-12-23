//! The wall clock as the milliseconds since 1970 that files, the wire and CloudKit records carry, and in the user's time
//! zone.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The whole milliseconds since 1970; 0 on a clock set before it.
pub fn now_ms() -> u64 {
    u64::try_from(since_epoch().as_millis()).unwrap_or(u64::MAX)
}

/// The milliseconds since 1970 with their fraction, as a JavaScript or CloudKit time; 0 on a clock set before it.
pub fn now_ms_f64() -> f64 {
    since_epoch().as_secs_f64() * 1000.0
}

/// `seconds` since 1970 broken down in the user's time zone by `localtime_r`; none where it cannot.
pub fn local_tm(seconds: u64) -> Option<libc::tm> {
    let seconds = libc::time_t::try_from(seconds).unwrap_or(0);
    // SAFETY: An all-zero `tm` is a valid value of the plain C struct, which `localtime_r` overwrites.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: Both pointers are to live locals of the right types for the call, which keeps neither.
    let filled = unsafe { libc::localtime_r(&raw const seconds, &raw mut tm) };
    (!filled.is_null()).then_some(tm)
}

fn since_epoch() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_readings_agree_on_the_millisecond() {
        let before = now_ms();
        let fine = now_ms_f64();
        let after = now_ms();
        assert!(before > 1_700_000_000_000);
        assert!(
            fine >= before as f64 && fine < (after + 1) as f64,
            "{before} {fine} {after}"
        );
    }
}
