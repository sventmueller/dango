//! The controls a schedule is set with: times of day, single times and the days of the week, as the user's calendar
//! writes them.

use ide_automations::{Moment, Weekday};
use ide_ui_common::util::ns;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSAccessibility, NSDatePicker, NSDatePickerElementFlags, NSDatePickerStyle, NSSegmentSwitchTracking,
    NSSegmentedControl,
};
use objc2_foundation::{NSArray, NSCalendar, NSDate, NSString, NSTimeZone};
use splat_i18n::t;

pub use ide_ui_settings::day_and_time;

/// Whom a control tells of a change, and how.
pub type Chooses<'a> = (MainThreadMarker, (&'a AnyObject, Sel));

fn date_field((mtm, choice): Chooses<'_>, elements: NSDatePickerElementFlags) -> Retained<NSDatePicker> {
    let field = NSDatePicker::new(mtm);
    field.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
    field.setDatePickerElements(elements);
    ide_ui_common::util::set_action(&field, choice.0, choice.1);
    field
}

/// A field for a time of day, `at`, which knows no time zone.
pub fn clock_field((mtm, choice): Chooses<'_>, at: Moment) -> Retained<NSDatePicker> {
    let field = date_field((mtm, choice), NSDatePickerElementFlags::HourMinute);
    field.setTimeZone(Some(&NSTimeZone::timeZoneForSecondsFromGMT(0)));
    field.setDateValue(&NSDate::dateWithTimeIntervalSince1970(f64::from(at.0) * 60.0));
    field
}

/// A field for a day and time of this Mac, `seconds` since 1970.
pub fn time_field((mtm, choice): Chooses<'_>, seconds: u64) -> Retained<NSDatePicker> {
    let elements = NSDatePickerElementFlags::HourMinute | NSDatePickerElementFlags::YearMonthDay;
    let field = date_field((mtm, choice), elements);
    #[expect(
        clippy::cast_precision_loss,
        reason = "seconds since 1970 stay far below f64's exact range"
    )]
    field.setDateValue(&NSDate::dateWithTimeIntervalSince1970(seconds as f64));
    field
}

/// The time of day in a [`clock_field`].
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the minutes of a day and the seconds since 1970, cut to whole ones"
)]
pub fn clock_of(field: &NSDatePicker) -> Moment {
    Moment((field.dateValue().timeIntervalSince1970() / 60.0).rem_euclid(24.0 * 60.0) as u16)
}

/// The day and time in a [`time_field`], in seconds since 1970.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "seconds since 1970, cut to a whole minute"
)]
pub fn time_of(field: &NSDatePicker) -> u64 {
    (field.dateValue().timeIntervalSince1970() / 60.0).max(0.0) as u64 * 60
}

/// A control for days of the week, those `chosen` on.
pub fn days_field((mtm, choice): Chooses<'_>, chosen: &[Weekday]) -> Retained<NSSegmentedControl> {
    let names: Vec<Retained<NSString>> = weekdays().iter().map(|day| ns(day)).collect();
    // SAFETY: Without a target and an action the control sends nothing; both are set below.
    let days = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&names),
            NSSegmentSwitchTracking::SelectAny,
            None,
            None,
            mtm,
        )
    };
    ide_ui_common::util::set_action(&days, choice.0, choice.1);
    days.setAccessibilityLabel(Some(&ns(t("Wochentage"))));
    for (at, day) in (0..).zip(Weekday::ALL) {
        days.setSelected_forSegment(chosen.contains(&day), at);
    }
    days
}

/// The days a [`days_field`] has on.
pub fn days_of(field: &NSSegmentedControl) -> Vec<Weekday> {
    let days = (0..)
        .zip(Weekday::ALL)
        .filter(|(at, _)| field.isSelectedForSegment(*at));
    days.map(|(_, day)| day).collect()
}

/// The names of the weekdays as the user's calendar shortens them, Monday first.
pub fn weekdays() -> Vec<String> {
    let symbols = NSCalendar::currentCalendar().shortStandaloneWeekdaySymbols();
    let mut days: Vec<String> = symbols.iter().map(|day| day.to_string()).collect();
    if !days.is_empty() {
        days.rotate_left(1);
    }
    days
}
