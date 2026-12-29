//! How a line says its time: how long ago, since when, or when next.

use splat_i18n::{t, tf};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// The time a line shows, in seconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// It waits since then.
    Ago(u64),
    /// It runs since then.
    Since(u64),
    /// It happened then.
    At(u64),
    /// It comes then.
    Due(u64),
}

/// A time as the user's locale writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// How many calendar days it lies after today, negative before.
    pub days: i64,
    /// The time of the day alone.
    pub time: String,
    /// The day and the time.
    pub date: String,
    /// The day alone.
    pub day: String,
}

impl When {
    /// The time in words at `now`.
    pub fn words(self, now: u64, written: impl Fn(u64) -> Written) -> String {
        match self {
            When::Ago(at) => ago(now.saturating_sub(at)).unwrap_or_else(|| on_day(&written(at))),
            When::Since(at) => since(now.saturating_sub(at)).unwrap_or_else(|| tf("seit {}", &[&written(at).date])),
            When::At(at) => on_day(&written(at)),
            When::Due(at) if at <= now => t("gleich").to_owned(),
            When::Due(at) => due(&written(at)),
        }
    }
}

/// None for longer than a day.
fn ago(seconds: u64) -> Option<String> {
    match seconds {
        0..MINUTE => Some(t("gerade eben").to_owned()),
        MINUTE..HOUR => Some(tf("vor {} Min.", &[&(seconds / MINUTE).to_string()])),
        HOUR..DAY => Some(tf("vor {} Std.", &[&(seconds / HOUR).to_string()])),
        _ => None,
    }
}

/// None for longer than a day.
fn since(seconds: u64) -> Option<String> {
    match seconds {
        0..MINUTE => Some(t("gerade eben").to_owned()),
        MINUTE..HOUR => Some(tf("seit {} Min.", &[&(seconds / MINUTE).to_string()])),
        HOUR..DAY => Some(tf("seit {} Std.", &[&(seconds / HOUR).to_string()])),
        _ => None,
    }
}

fn on_day(written: &Written) -> String {
    match written.days {
        0 => written.time.clone(),
        -1 => tf("gestern, {}", &[&written.time]),
        _ => written.date.clone(),
    }
}

fn due(written: &Written) -> String {
    match written.days {
        0 => tf("heute, {}", &[&written.time]),
        1 => tf("morgen, {}", &[&written.time]),
        _ => written.date.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 10 * DAY;

    fn written(at: u64) -> Written {
        Written {
            days: (at / DAY).cast_signed() - (NOW / DAY).cast_signed(),
            time: "03:12".into(),
            date: "28.12., 03:12".into(),
            day: "28.12.".into(),
        }
    }

    fn words(when: When) -> String {
        when.words(NOW, written)
    }

    #[test]
    fn what_waits_says_how_long_ago_it_began() {
        assert_eq!(words(When::Ago(NOW - 5)), t("gerade eben"));
        assert_eq!(words(When::Ago(NOW - 4 * MINUTE)), tf("vor {} Min.", &["4"]));
        assert_eq!(words(When::Ago(NOW - HOUR)), tf("vor {} Std.", &["1"]));
        assert_eq!(words(When::Ago(NOW - DAY)), tf("gestern, {}", &["03:12"]));
        assert_eq!(words(When::Ago(NOW - 3 * DAY)), "28.12., 03:12");
        // A server whose clock is ahead.
        assert_eq!(words(When::Ago(NOW + 5)), t("gerade eben"));
    }

    #[test]
    fn what_runs_says_since_when() {
        assert_eq!(words(When::Since(NOW - 12 * MINUTE)), tf("seit {} Min.", &["12"]));
        assert_eq!(words(When::Since(NOW - 2 * HOUR)), tf("seit {} Std.", &["2"]));
        assert_eq!(words(When::Since(NOW - 2 * DAY)), tf("seit {}", &["28.12., 03:12"]));
    }

    #[test]
    fn a_time_of_today_needs_no_day_and_the_next_one_names_it() {
        assert_eq!(words(When::At(NOW)), "03:12");
        assert_eq!(words(When::Due(NOW + HOUR)), tf("heute, {}", &["03:12"]));
        assert_eq!(words(When::Due(NOW + DAY)), tf("morgen, {}", &["03:12"]));
        assert_eq!(words(When::Due(NOW + 2 * DAY)), "28.12., 03:12");
        assert_eq!(words(When::Due(NOW - 1)), t("gleich"));
    }
}
