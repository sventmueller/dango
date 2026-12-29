//! Times as the user's locale and calendar write them.

use ide_central::model::Written;
use objc2_foundation::{NSCalendar, NSDate, NSDateFormatter, NSDateFormatterStyle};

const DAY: f64 = 86_400.0;

pub(crate) fn written(seconds: u64) -> Written {
    let date = date_of(seconds);
    let text = |day| {
        NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(&date, day, NSDateFormatterStyle::ShortStyle)
            .to_string()
    };
    Written {
        days: days_until(&date),
        time: text(NSDateFormatterStyle::NoStyle),
        date: text(NSDateFormatterStyle::ShortStyle),
        day: NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(
            &date,
            NSDateFormatterStyle::LongStyle,
            NSDateFormatterStyle::NoStyle,
        )
        .to_string(),
    }
}

fn date_of(seconds: u64) -> objc2::rc::Retained<NSDate> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "seconds since 1970 stay far below f64's exact range"
    )]
    NSDate::dateWithTimeIntervalSince1970(seconds as f64)
}

/// How many calendar days `date` lies after today; rounded, as a day is an hour longer or shorter when the clocks change.
fn days_until(date: &NSDate) -> i64 {
    let calendar = NSCalendar::currentCalendar();
    let (today, day) = (
        calendar.startOfDayForDate(&NSDate::now()),
        calendar.startOfDayForDate(date),
    );
    #[expect(clippy::cast_possible_truncation, reason = "a number of days")]
    let days = (day.timeIntervalSinceDate(&today) / DAY).round() as i64;
    days
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn days_are_the_calendars_not_stretches_of_a_day() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("after 1970")
            .as_secs();
        assert_eq!(written(now).days, 0);
        assert_eq!(written(now + 7 * 86_400).days, 7);
        assert_eq!(written(now - 7 * 86_400).days, -7);
        assert!(!written(now).time.is_empty() && written(now).date.contains(&written(now).time));
    }
}
