//! When an automation is due, in the local time of the machine it runs on.

#[cfg(feature = "server")]
use ide_core::clock::{local_seconds, local_tm};
use serde::{Deserialize, Serialize};

#[cfg(feature = "server")]
const MINUTE: u64 = 60;
const DAY_MINUTES: u16 = 24 * 60;

/// A time of day in minutes since midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Moment(pub u16);

impl Moment {
    pub fn of(hour: u16, minute: u16) -> Moment {
        Moment(hour * 60 + minute)
    }

    pub fn hour(self) -> u16 {
        self.0 / 60
    }

    pub fn minute(self) -> u16 {
        self.0 % 60
    }
}

/// A day of the week, Monday first as 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Weekday(pub u8);

impl Weekday {
    pub const ALL: [Weekday; 7] = [
        Weekday(1),
        Weekday(2),
        Weekday(3),
        Weekday(4),
        Weekday(5),
        Weekday(6),
        Weekday(7),
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "every", rename_all = "snake_case")]
pub enum Schedule {
    Minutes {
        count: u32,
    },
    /// On `days`, or on every day where it names none.
    Day {
        at: Moment,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        days: Vec<Weekday>,
    },
    /// On `day`, or on the last day of a month that has fewer.
    Month {
        day: u8,
        at: Moment,
    },
    /// A single time, in seconds since 1970.
    Once {
        time: u64,
    },
    /// One of a newer version, which is never due here.
    #[serde(other)]
    Unknown,
}

impl Schedule {
    pub fn is_valid(&self) -> bool {
        match self {
            Schedule::Minutes { count } => (1..=u32::from(DAY_MINUTES) * 31).contains(count),
            Schedule::Day { at, days } => at.0 < DAY_MINUTES && days.iter().all(|day| Weekday::ALL.contains(day)),
            Schedule::Month { day, at } => at.0 < DAY_MINUTES && (1..=31).contains(day),
            Schedule::Once { time } => *time > 0,
            Schedule::Unknown => false,
        }
    }

    #[cfg(feature = "server")]
    /// The first time after `after` it is due, both in seconds since 1970.
    pub fn next(&self, after: u64) -> Option<u64> {
        if !self.is_valid() {
            return None;
        }
        if let Schedule::Minutes { count } = self {
            return Some(after + u64::from(*count) * MINUTE);
        }
        if let Schedule::Once { time } = self {
            return Some(*time).filter(|time| *time > after);
        }
        let now = local_tm(after)?;
        let time = |month: i32, day: i32, at: Moment| {
            local_seconds(
                (now.tm_year, now.tm_mon + month, day),
                (i32::from(at.hour()), i32::from(at.minute())),
            )
            .filter(|due| *due > after)
        };
        match self {
            // Eight days, as today's time may have passed.
            Schedule::Day { at, days } => (0..=7).find_map(|ahead| {
                let weekday = (now.tm_wday + ahead + 6) % 7 + 1;
                let named = days.is_empty() || days.iter().any(|day| i32::from(day.0) == weekday);
                named.then(|| time(0, now.tm_mday + ahead, *at)).flatten()
            }),
            Schedule::Month { day, at } => (0..=1).find_map(|ahead| {
                let last = days_in(now.tm_year + 1900, now.tm_mon + ahead);
                time(ahead, i32::from(*day).min(last), *at)
            }),
            Schedule::Minutes { .. } | Schedule::Once { .. } | Schedule::Unknown => None,
        }
    }
}

/// How many days month `month` of `year` has, counted from 0 and on into the next year.
#[cfg(feature = "server")]
fn days_in(year: i32, month: i32) -> i32 {
    let year = year + month.div_euclid(12);
    match month.rem_euclid(12) {
        3 | 5 | 8 | 10 => 30,
        1 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        1 => 28,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(month: i32, day: i32, hour: i32, minute: i32) -> u64 {
        local_seconds((126, month - 1, day), (hour, minute)).unwrap()
    }

    #[test]
    fn a_day_is_due_at_its_time_today_or_on_the_next_day_it_names() {
        let daily = Schedule::Day {
            at: Moment::of(7, 30),
            days: Vec::new(),
        };
        assert_eq!(daily.next(at(12, 24, 6, 0)), Some(at(12, 24, 7, 30)));
        assert_eq!(daily.next(at(12, 24, 7, 30)), Some(at(12, 25, 7, 30)), "not twice");
        assert_eq!(daily.next(at(12, 31, 8, 0)), local_seconds((127, 0, 1), (7, 30)));
        // 2026-12-24 is a Thursday.
        let mondays = Schedule::Day {
            at: Moment::of(7, 30),
            days: vec![Weekday(1)],
        };
        assert_eq!(mondays.next(at(12, 24, 6, 0)), Some(at(12, 28, 7, 30)));
        let thursdays = Schedule::Day {
            at: Moment::of(7, 30),
            days: vec![Weekday(4)],
        };
        assert_eq!(
            thursdays.next(at(12, 24, 9, 0)),
            Some(at(12, 31, 7, 30)),
            "a week later"
        );
    }

    #[test]
    fn a_month_without_the_day_is_due_on_its_last() {
        let last = Schedule::Month {
            day: 31,
            at: Moment::of(0, 5),
        };
        assert_eq!(last.next(at(1, 31, 0, 5)), Some(at(2, 28, 0, 5)));
        assert_eq!(last.next(at(2, 28, 1, 0)), Some(at(3, 31, 0, 5)));
        assert_eq!(days_in(2028, 1), 29);
        assert_eq!(days_in(2027, 13), 29, "February of the year after");
    }

    #[test]
    fn minutes_count_from_the_last_time_and_nonsense_is_never_due() {
        assert_eq!(Schedule::Minutes { count: 15 }.next(1000), Some(1900));
        assert_eq!(Schedule::Minutes { count: 0 }.next(1000), None);
        let late = Schedule::Day {
            at: Moment(DAY_MINUTES),
            days: Vec::new(),
        };
        assert_eq!(late.next(1000), None);
        let once = Schedule::Once { time: 2000 };
        assert_eq!((once.next(1000), once.next(2000)), (Some(2000), None));
        let newer: Schedule = serde_json::from_str(r#"{"every": "eclipse", "at": 3}"#).unwrap();
        assert_eq!((newer.next(1000), newer), (None, Schedule::Unknown));
    }
}
