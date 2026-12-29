//! The part of an automation's form that says when it runs.

use ide_ui_common::util::ns;
use ide_ui_settings::form::{self as page, Row};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSDatePicker, NSPopUpButton, NSSegmentedControl, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::AutomationTab;
use super::form::{About, field, picked, place_in};
use crate::draft::{Draft, Every, Field};
use crate::model::zone;
use crate::services::looks_words;
use crate::when::{clock_field, clock_of, days_field, days_of, time_field, time_of};

pub(super) struct ScheduleForm {
    every: Retained<NSPopUpButton>,
    /// What the schedule means where the automation waits for something new.
    looks: Retained<NSTextField>,
    minutes: Retained<NSTextField>,
    days: Retained<NSSegmentedControl>,
    day: Retained<NSPopUpButton>,
    at: Retained<NSDatePicker>,
    time: Retained<NSDatePicker>,
}

impl ScheduleForm {
    pub(super) fn new(tab: &AutomationTab, draft: &Draft) -> ScheduleForm {
        let mtm = tab.mtm();
        let choice = (tab as &AnyObject, sel!(ideAutomationChoice:));
        ScheduleForm {
            every: page::popup(
                mtm,
                choice,
                Every::ALL.map(Every::words),
                place_in(&Every::ALL, |every| *every == draft.every),
            ),
            looks: page::note_field(mtm, looks_words(), page::TEXT),
            minutes: field(tab, &draft.minutes, 80.0),
            days: days_field((mtm, choice), &draft.days),
            day: page::popup(
                mtm,
                choice,
                (1..=31).map(|day: u8| day.to_string()),
                usize::from(draft.day).saturating_sub(1),
            ),
            at: clock_field((mtm, choice), draft.at),
            time: time_field((mtm, choice), draft.time),
        }
    }

    pub(super) fn group(&self, mtm: MainThreadMarker, about: &About) -> Retained<NSView> {
        let server_time = if about.on_this_mac {
            None
        } else {
            Some(tf("In der Zeit des Servers, {}", &[&zone(about.offset)]))
        };
        let at = Row::new(mtm, t("Uhrzeit"), &self.at);
        page::flexible_grid(
            mtm,
            &[
                Row::new(mtm, t("Wiederholung"), &self.every),
                Row::under(&self.looks),
                Row::new(mtm, t("Minuten zwischen zwei Läufen"), &self.minutes),
                Row::new(mtm, t("Wochentage"), &self.days),
                Row::new(mtm, t("Tag des Monats"), &self.day).detail(mtm, t("In kürzeren Monaten am letzten Tag.")),
                match &server_time {
                    Some(words) => at.detail(mtm, words),
                    None => at,
                },
                Row::new(mtm, t("Zeitpunkt"), &self.time).detail(
                    mtm,
                    t("In der Zeit dieses Macs. Danach schaltet sich die Automation aus."),
                ),
            ],
        )
    }

    pub(super) fn take_in(&self, draft: &mut Draft) {
        if let Some(every) = picked(&self.every, &Every::ALL) {
            draft.every = *every;
        }
        draft.minutes = self.minutes.stringValue().to_string();
        draft.days = days_of(&self.days);
        draft.day = u8::try_from(self.day.indexOfSelectedItem() + 1).unwrap_or(1);
        draft.at = clock_of(&self.at);
        if draft.every == Every::Once {
            draft.time = time_of(&self.time);
        }
    }

    /// Shows the rows that go with the chosen schedule.
    pub(super) fn arrange(&self, draft: &Draft) {
        page::show(&self.looks, draft.watches());
        self.offer_once(!draft.watches());
        page::show(&self.minutes, draft.every == Every::Minutes);
        page::show(&self.days, draft.every == Every::Day);
        page::show(&self.day, draft.every == Every::Month);
        page::show(&self.at, matches!(draft.every, Every::Day | Every::Month));
        page::show(&self.time, draft.every == Every::Once);
    }

    /// A look for something new that is made once finds nothing, as it only remembers what is there already.
    fn offer_once(&self, can: bool) {
        self.every.setAutoenablesItems(false);
        let place = place_in(&Every::ALL, |every| *every == Every::Once);
        let entry = isize::try_from(place)
            .ok()
            .and_then(|place| self.every.itemAtIndex(place));
        if let Some(entry) = entry {
            entry.setEnabled(can);
        }
    }

    /// Shows the schedule of `draft`, which something else than the form changed.
    pub(super) fn show(&self, draft: &Draft) {
        page::choose(&self.every, place_in(&Every::ALL, |every| *every == draft.every));
        self.minutes.setStringValue(&ns(&draft.minutes));
    }

    /// The control of `field`, one of the schedule.
    pub(super) fn control(&self, field: Field) -> &NSView {
        match field {
            Field::Days => &self.days,
            Field::Minutes => &self.minutes,
            Field::Time => &self.time,
            _ => &self.every,
        }
    }
}
