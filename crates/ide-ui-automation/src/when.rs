//! Times and the days of the week as the user's calendar writes them.

use objc2_foundation::NSCalendar;

pub(crate) use ide_ui_settings::day_and_time;

/// The names of the weekdays as the user's calendar shortens them, Monday first.
pub(crate) fn weekdays() -> Vec<String> {
    let symbols = NSCalendar::currentCalendar().shortStandaloneWeekdaySymbols();
    let mut days: Vec<String> = symbols.iter().map(|day| day.to_string()).collect();
    if !days.is_empty() {
        days.rotate_left(1);
    }
    days
}
