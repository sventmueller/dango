//! Reading the times the CLI names as text.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The time `text` names in ISO 8601 with its offset from UTC, such as `2026-11-09T22:00:00Z`; `None` for anything else
/// and before 1970. Parts of a second are left out.
pub(crate) fn read(text: &str) -> Option<SystemTime> {
    let (date, time) = text.split_once('T')?;
    let [year, month, day] = numbers(date, '-')?;
    let zone = time.find(['Z', '+', '-'])?;
    let (clock, zone) = time.split_at(zone);
    let [hours, minutes, seconds] = numbers(clock.split('.').next()?, ':')?;
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if hours > 24 || minutes > 59 || seconds > 60 {
        return None;
    }
    // Howard Hinnant's days-from-civil algorithm, with the year beginning in March.
    let year = if month <= 2 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = 365 * year + year / 4 - year / 100 + year / 400 + of_year - 719_468;
    let local = days * 86_400 + hours * 3600 + minutes * 60 + seconds;
    let seconds = u64::try_from(local - offset(zone)?).ok()?;
    Some(UNIX_EPOCH + Duration::from_secs(seconds))
}

/// The three numbers of `text` between two `separator`s.
fn numbers(text: &str, separator: char) -> Option<[i64; 3]> {
    let parts: Vec<i64> = (text.split(separator))
        .map(|part| {
            part.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| part.parse().ok())?
        })
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// The seconds `zone`, such as `Z` or `+02:00`, is ahead of UTC.
fn offset(zone: &str) -> Option<i64> {
    let ahead = match zone.chars().next()? {
        'Z' => return (zone == "Z").then_some(0),
        '+' => 1,
        _ => -1,
    };
    let digits: String = zone[1..].chars().filter(|c| *c != ':').collect();
    if digits.len() != 4 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number: i64 = digits.parse().ok()?;
    Some(ahead * (number / 100 * 3600 + number % 100 * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_with_its_offset_is_read_and_anything_else_is_none() {
        let at = |seconds| Some(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(read("1970-01-01T00:00:00Z"), at(0));
        assert_eq!(read("2025-12-09T12:10:45Z"), at(1_765_282_245));
        assert_eq!(read("2025-12-09T14:10:45.123456+02:00"), at(1_765_282_245));
        assert_eq!(read("2025-12-09T07:10:45-0500"), at(1_765_282_245));
        assert_eq!(read("2024-02-29T00:00:00Z"), at(1_709_164_800));
        for broken in [
            "",
            "tomorrow",
            "Tue",
            "2025-12-09",
            "2025-12-09T12:10:45",
            "2025-13-09T12:10:45Z",
            "2025-12-09T12:10Z",
            "2025-12-09T12:10:45Zulu",
            "2025-12-09T12:10:45+é",
            "1969-12-31T23:59:59Z",
            "99999999999999999999-01-01T00:00:00Z",
        ] {
            assert_eq!(read(broken), None, "{broken}");
        }
    }
}
