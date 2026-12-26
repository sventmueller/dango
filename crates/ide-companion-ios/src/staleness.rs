//! How old what a screen shows is, once it is old enough to say so (E281).

#[cfg(target_os = "ios")]
pub(crate) mod footer;

use splat_i18n::{t, tf};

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

/// The footer's text: the age, then why the last read failed, if it did, then the hint, which goes on a line of its
/// own after a reason so the reason does not break across lines.
pub(crate) fn line(age: Age, reason: Option<&str>, hint: bool) -> String {
    let stand = match age {
        Age::Seconds(n) => tf("Stand vor {} s", &[&n.to_string()]),
        Age::Minutes(n) => tf("Stand vor {} min", &[&n.to_string()]),
        Age::Hours(n) => tf("Stand vor {} h", &[&n.to_string()]),
    };
    let hint = hint.then(|| t("Zum Aktualisieren nach unten ziehen"));
    match (reason, hint) {
        (Some(reason), Some(hint)) => format!("{stand} · {reason}\n{hint}"),
        (Some(reason), None) => format!("{stand} · {reason}"),
        (None, Some(hint)) => format!("{stand} · {hint}"),
        (None, None) => stand,
    }
}

/// The footer's text with `note`, which shows whatever the age, below the `line` about it.
pub(crate) fn with_note(line: Option<String>, note: Option<&str>) -> Option<String> {
    match (line, note) {
        (Some(line), Some(note)) => Some(format!("{line}\n{note}")),
        (line, note) => line.or_else(|| note.map(str::to_owned)),
    }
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

    #[test]
    fn the_line_gives_the_age_then_the_reason_then_the_hint() {
        assert_eq!(line(Age::Seconds(9), None, false), "Stand vor 9 s");
        assert_eq!(
            line(Age::Minutes(3), None, true),
            "Stand vor 3 min · Zum Aktualisieren nach unten ziehen"
        );
        assert_eq!(line(Age::Hours(2), Some("Offline"), false), "Stand vor 2 h · Offline");
        assert_eq!(
            line(Age::Hours(2), Some("Offline"), true),
            "Stand vor 2 h · Offline\nZum Aktualisieren nach unten ziehen"
        );
    }

    #[test]
    fn a_note_shows_also_while_the_read_is_current() {
        let line = || Some("Stand vor 9 s".to_owned());
        assert_eq!(with_note(None, None), None);
        assert_eq!(with_note(line(), None), line());
        assert_eq!(
            with_note(None, Some("A Mac is missing")).as_deref(),
            Some("A Mac is missing")
        );
        assert_eq!(
            with_note(line(), Some("A Mac is missing")).as_deref(),
            Some("Stand vor 9 s\nA Mac is missing")
        );
    }
}
