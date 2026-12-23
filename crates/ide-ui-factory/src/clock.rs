//! The wall clock as the Leitstand reads it.

/// The wall clock in milliseconds, for how long ago something was.
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The local day of the wall clock `wall`, such as `2026-11-16`, by the rule the app keys the daily account with.
pub(crate) fn local_day(wall: u64) -> String {
    let seconds = libc::time_t::try_from(wall / 1000).unwrap_or(0);
    // SAFETY: An all-zero `tm` is a valid value of the plain C struct, which `localtime_r` overwrites.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: Both pointers are to live locals of the right types for the call, which keeps neither.
    let filled = unsafe { libc::localtime_r(&raw const seconds, &raw mut tm) };
    if filled.is_null() {
        return "1970-01-01".into();
    }
    format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-06-15 12:00 UTC.
    const MIDSUMMER: u64 = 1_781_524_800_000;

    /// 2026-01-01 12:00 UTC.
    const NEW_YEAR: u64 = 1_767_268_800_000;

    const DAY: u64 = 86_400_000;

    #[test]
    fn a_day_reads_as_year_month_day_with_leading_zeros() {
        let day = local_day(MIDSUMMER);
        assert!(
            ["2026-06-14", "2026-06-15", "2026-06-16"].contains(&day.as_str()),
            "{day}"
        );
    }

    #[test]
    fn a_day_around_new_year_has_the_right_year() {
        let day = local_day(NEW_YEAR);
        assert!(
            ["2025-12-31", "2026-01-01", "2026-01-02"].contains(&day.as_str()),
            "{day}"
        );
    }

    #[test]
    fn days_two_days_apart_follow_each_other_in_text_order() {
        let mut wall = NEW_YEAR;
        let mut before = local_day(wall);
        for _ in 0..200 {
            wall += 2 * DAY;
            let day = local_day(wall);
            assert!(day > before, "{before} then {day}");
            before = day;
        }
    }
}
