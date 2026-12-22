//! How old what a screen shows is, once it is old enough to say so (E281).

#[cfg(target_os = "ios")]
pub(crate) mod footer;

/// What was read from iCloud less than this long ago, in milliseconds, counts as current and shows no age.
pub(crate) const FRESH_MS: f64 = 5_000.0;

/// The age of the last successful read, in the largest whole unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Age {
    Seconds(u64),
    Minutes(u64),
    Hours(u64),
}

/// The age at `now` of a read at `read`, both in milliseconds since 1970; `None` while it is current.
pub(crate) fn age(read: f64, now: f64) -> Option<Age> {
    let elapsed = now - read;
    if elapsed.is_nan() || elapsed <= FRESH_MS {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a positive age in whole seconds"
    )]
    let seconds = (elapsed / 1000.0) as u64;
    Some(match seconds {
        0..60 => Age::Seconds(seconds),
        60..3600 => Age::Minutes(seconds / 60),
        _ => Age::Hours(seconds / 3600),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_of_five_seconds_ago_is_current() {
        assert_eq!(age(10_000.0, 10_000.0), None);
        assert_eq!(age(10_000.0, 10_000.0 + FRESH_MS), None);
        assert_eq!(age(f64::NAN, 10_000.0), None);
        assert_eq!(age(20_000.0, 10_000.0), None);
    }

    #[test]
    fn an_older_read_tells_its_age_in_the_largest_unit() {
        assert_eq!(age(0.0, 5_400.0), Some(Age::Seconds(5)));
        assert_eq!(age(0.0, 59_999.0), Some(Age::Seconds(59)));
        assert_eq!(age(0.0, 60_000.0), Some(Age::Minutes(1)));
        assert_eq!(age(0.0, 3_599_000.0), Some(Age::Minutes(59)));
        assert_eq!(age(0.0, 7_300_000.0), Some(Age::Hours(2)));
    }
}
