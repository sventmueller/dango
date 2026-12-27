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

/// The seconds since 1970 of a time in the user's time zone: the years since 1900, the month from 0 and the day, either
/// of which may run on past its end, with the hour and minute; none before 1970. A time the clocks skip is an hour later.
pub fn local_seconds((year, month, day): (i32, i32, i32), (hour, minute): (i32, i32)) -> Option<u64> {
    let as_utc = (days_to(1900 + i64::from(year), i64::from(month)) + i64::from(day) - 1) * 86_400
        + i64::from(hour) * 3_600
        + i64::from(minute) * 60;
    let ahead = |seconds: i64| Some(local_tm(u64::try_from(seconds).ok()?)?.tm_gmtoff);
    let near = as_utc - ahead(as_utc)?;
    u64::try_from(as_utc - ahead(near)?).ok()
}

/// The days from 1970 to the first of a month counted from 0, after Howard Hinnant's `days_from_civil`.
fn days_to(year: i64, month: i64) -> i64 {
    let from_march = year * 12 + month - 2;
    let (year, month) = (from_march.div_euclid(12), from_march.rem_euclid(12));
    let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + (153 * month + 2) / 5 - 719_468
}

fn since_epoch() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_time_and_its_seconds_agree_and_a_day_past_the_month_is_in_the_next() {
        let seconds = local_seconds((126, 0, 32), (7, 30)).unwrap();
        let tm = local_tm(seconds).unwrap();
        assert_eq!((tm.tm_year, tm.tm_mon, tm.tm_mday), (126, 1, 1));
        assert_eq!((tm.tm_hour, tm.tm_min), (7, 30));
    }

    #[test]
    fn every_day_of_some_years_is_found_again_by_its_local_time() {
        for day in 1..=1500 {
            let seconds = local_seconds((126, 0, day), (12, 0)).unwrap();
            let tm = local_tm(seconds).unwrap();
            assert_eq!((tm.tm_hour, tm.tm_min), (12, 0), "{day}");
            assert_eq!(
                local_seconds((tm.tm_year, tm.tm_mon, tm.tm_mday), (12, 0)),
                Some(seconds)
            );
            assert_eq!(
                days_to(2026, 0) + i64::from(day) - 1,
                days_to(1900 + i64::from(tm.tm_year), i64::from(tm.tm_mon)) + i64::from(tm.tm_mday) - 1
            );
        }
        assert_eq!(
            (days_to(1970, 0), days_to(2000, 2), days_to(2026, 12)),
            (0, 11_017, 20_819)
        );
    }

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
