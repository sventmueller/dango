//! The quiet hours on the page and in the set-up (docs/phase-43.md, E631). The times go to the server a moment after
//! the user stopped changing them, and the fields stay the same ones meanwhile, as a new one would forget which part
//! of the time is being typed.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use ide_automations::Moment;
use ide_central::wire::{Call, CentralSettings, QuietHours};
use ide_core::explain::Explained;
use ide_ui_automation::when::{clock_field, clock_of};
use ide_ui_settings::form::{self, Row};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, sel};
use objc2_app_kit::{NSDatePicker, NSView};
use objc2_foundation::NSObjectNSDelayedPerforming;
use splat_i18n::t;

use super::{CentralPage, Edit, Shown};
use crate::host::ask;

const SOON: Duration = Duration::from_millis(700);

/// The hours offered first.
fn usual() -> QuietHours {
    QuietHours {
        from: Moment::of(22, 0),
        to: Moment::of(7, 0),
    }
}

#[derive(Default)]
pub(super) struct Times {
    fields: RefCell<Option<[Retained<NSDatePicker>; 2]>>,
    /// What the user changed is not with the server yet.
    waits: Cell<bool>,
    /// Counts the changes, so only the answer to the last one settles the fields.
    turn: Cell<u64>,
}

impl Times {
    fn hours(&self) -> Option<QuietHours> {
        let fields = self.fields.borrow();
        let [from, to] = fields.as_ref()?;
        Some(QuietHours {
            from: clock_of(from),
            to: clock_of(to),
        })
    }

    /// Whether `now` differs from `before` only in times that the fields say already.
    pub(super) fn shows(&self, before: &Shown, now: &Shown) -> bool {
        let quiet = |shown: &Shown| shown.settings.as_ref().and_then(|settings| settings.quiet);
        let (Some(_), Some(hours)) = (quiet(before), quiet(now)) else {
            return false;
        };
        let mut same = before.clone();
        if let Some(settings) = &mut same.settings {
            settings.quiet = Some(hours);
        }
        same == *now && (self.waits.get() || self.hours() == Some(hours))
    }
}

impl CentralPage {
    pub(super) fn quiet_views(&self, mtm: MainThreadMarker, settings: &CentralSettings) -> Vec<Retained<NSView>> {
        let times = &self.ivars().quiet;
        let switch = form::switch(mtm, self, sel!(ideCentralQuiet:), settings.quiet.is_some());
        let mut rows = vec![Row::new(mtm, t("Ruhezeiten einhalten"), &switch)];
        let hours = times.hours().filter(|_| times.waits.get()).or(settings.quiet);
        let fields = settings.quiet.and(hours).map(|hours| {
            let change = (self as &AnyObject, sel!(ideCentralQuietTimes:));
            [hours.from, hours.to].map(|at| clock_field((mtm, change), at))
        });
        if let Some([from, to]) = &fields {
            rows.push(Row::new(mtm, t("Von"), from));
            rows.push(Row::new(mtm, t("Bis"), to));
        }
        times.fields.replace(fields);
        let mut views = form::section(
            mtm,
            t("Ruhezeiten"),
            t(
                "In dieser Zeit kommen keine Mitteilungen. In der Zentrale steht weiter alles, und Erinnerungen melden sich trotzdem.",
            ),
        );
        views.push(form::grid(mtm, &rows));
        views
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn show_quiet(&self) {
        if let Some([_, last]) = &*self.ivars().quiet.fields.borrow() {
            last.scrollRectToVisible(last.bounds());
        }
    }

    pub(crate) fn turn_quiet(&self, on: bool) {
        self.forget_change();
        self.edit(Edit::Quiet(on.then(usual)));
    }

    fn forget_change(&self) {
        let times = &self.ivars().quiet;
        times.waits.set(false);
        times.turn.set(times.turn.get() + 1);
    }

    /// Has the server get the times once the user stopped changing them.
    pub(super) fn quiet_soon(&self) {
        self.forget_change();
        self.ivars().quiet.waits.set(true);
        let object: &NSObject = self;
        // SAFETY: Cancels only this page's own wait, whose selector takes no argument.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(object, sel!(ideCentralKeepQuiet), None);
        }
        // SAFETY: A selector without arguments that this class answers; the run loop retains the object until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideCentralKeepQuiet), None, SOON.as_secs_f64()) };
    }

    pub(super) fn keep_quiet(&self) {
        let times = &self.ivars().quiet;
        let Some(hours) = times.hours().filter(|_| times.waits.get()) else {
            return;
        };
        let turn = times.turn.get();
        let me = Weak::from(self);
        ask(
            Call::KeepQuiet { hours: Some(hours) },
            move |answer: Result<CentralSettings, Explained>| {
                let Some(me) = me.load().filter(|me| me.ivars().quiet.turn.get() == turn) else {
                    return;
                };
                me.ivars().quiet.waits.set(false);
                match answer {
                    Ok(settings) => me.change(|shown| {
                        // The rest may be older than what a change made at the same time brought.
                        if let Some(shown) = &mut shown.settings {
                            shown.quiet = settings.quiet;
                        }
                        shown.problem = None;
                    }),
                    Err(why) => me.fail(why.0),
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use ide_central::wire::VisibleProjects;

    use super::*;

    fn shown(quiet: Option<QuietHours>, on: bool) -> Shown {
        Shown {
            settings: Some(CentralSettings {
                central: "c".into(),
                on,
                visible: VisibleProjects::All { except: Vec::new() },
                choices: Vec::new(),
                quiet,
            }),
            ..Shown::default()
        }
    }

    #[test]
    fn times_under_way_do_not_draw_the_page_anew_but_anything_else_does() {
        let other = QuietHours {
            to: Moment::of(6, 0),
            ..usual()
        };
        let times = Times::default();
        assert!(!times.shows(&shown(Some(usual()), true), &shown(Some(other), true)));
        times.waits.set(true);
        assert!(times.shows(&shown(Some(usual()), true), &shown(Some(other), true)));
        assert!(!times.shows(&shown(Some(usual()), true), &shown(Some(other), false)));
        assert!(!times.shows(&shown(None, true), &shown(Some(other), true)));
        assert!(!times.shows(&shown(Some(usual()), true), &shown(None, true)));
        assert!(usual().is_valid());
    }
}
