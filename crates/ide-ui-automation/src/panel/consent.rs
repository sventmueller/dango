//! The user's agreement to an automation somebody else made or changed, given in the panel after everything it does
//! was shown.

use std::collections::BTreeSet;

use ide_automations::wire::{Call, ListedAutomation};
use ide_automations::{Automation, Work};
use ide_core::explain::Explained;
use ide_ui_common::alert::{Alert, Role, first, text};
use ide_ui_common::{build, style};
use objc2::rc::Weak;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_foundation::NSSize;
use splat_i18n::{t, tf};

use super::AutomationPanel;
use crate::host::{Answer, Place, host, read_services};
use crate::lines::Subject;
use crate::model::Words;
use crate::services::{Services, whole};
use crate::when;

/// The connections `automation` uses, once each.
fn connections(automation: &Automation) -> Vec<String> {
    let Some(services) = automation.work.services() else {
        return Vec::new();
    };
    let ids: BTreeSet<&str> = services.uses().map(|(connection, _)| connection).collect();
    ids.into_iter().map(str::to_owned).collect()
}

impl AutomationPanel {
    /// Shows what the automation in the row of `sender`, or else the chosen one, does, for the user to agree to.
    pub(super) fn ask_to_agree(&self, sender: Option<&AnyObject>) {
        let subject = match build::place_of(sender) {
            Some(place) if sender.is_some_and(|sender| sender.downcast_ref::<objc2_app_kit::NSButton>().is_some()) => {
                self.ivars().rows.borrow().get(place).map(|row| row.subject.clone())
            }
            _ => self.chosen(),
        };
        let (Some(Subject::Agree(id)), Some(place)) = (subject, self.place()) else {
            return;
        };
        // The mark has to be of the very state the sheet is about to show.
        let on = place.clone();
        self.ask(&place, Call::List {}, move |me, answer| match answer {
            Ok(Answer::List(listed)) => {
                let offset = listed.offset;
                let mut entries = listed.automations.iter();
                match entries.find(|entry| entry.automation.id == id).cloned() {
                    Some(entry) => me.read_whole(on, entry, offset),
                    None => me.heard(Answer::List(listed)),
                }
            }
            Ok(_) => {}
            Err(why) => me.tell(t("Was die Automation tut, ließ sich nicht lesen"), &why.0),
        });
    }

    fn read_whole(&self, place: Place, entry: ListedAutomation, offset: i32) {
        let me = Weak::from(self);
        let looked = connections(&entry.automation);
        let then = move |answer: Result<Services, Explained>| {
            let Some(me) = me.load() else { return };
            match answer {
                Ok(services) => me.show_whole(entry, &services, offset),
                Err(why) => me.tell(t("Was die Automation tut, ließ sich nicht lesen"), &why.0),
            }
        };
        read_services(place, looked, Box::new(then));
    }

    fn show_whole(&self, entry: ListedAutomation, services: &Services, offset: i32) {
        let window = self.ivars().window.window();
        let Some(window) = window.filter(|window| window.attachedSheet().is_none()) else {
            return;
        };
        let ListedAutomation { automation, mark, .. } = entry;
        let days = when::weekdays();
        let words = Words {
            time: &when::day_and_time,
            days: &days,
        };
        let body = whole(&automation, services, offset, &words);
        let mtm = self.mtm();
        let label = Some(t("Was die Automation tut"));
        let field = text::field(mtm, NSSize::new(480.0, 260.0), &style::body(), &body, label);
        let me = Weak::from(self);
        Alert::new(mtm, &tf("„{}“ bestätigen?", &[&automation.name]))
            .informative(if matches!(automation.work, Work::Session(_)) {
                t("Danach läuft sie nach Zeitplan. Bestätigt ist genau das, was hier steht; jede Änderung wartet wieder auf dich.")
            } else {
                t("Danach läuft sie nach Zeitplan und fragt nicht mehr. Bestätigt ist genau das, was hier steht; jede Änderung wartet wieder auf dich.")
            })
            .accessory(&field)
            .button(t("Bestätigen"), Role::Plain)
            .button(t("Abbrechen"), Role::CancelOnEscape)
            .sheet(&window, move |response| {
                if let Some(me) = me.load().filter(|_| first(response)) {
                    me.change(Call::Agree {
                        id: automation.id,
                        // Without one the server names what keeps it from running, and agrees to nothing.
                        mark: mark.unwrap_or_default(),
                    });
                }
            });
    }

    /// Opens the settings of the services of the window's server.
    pub(super) fn show_services(&self) {
        host().show_services(self.place().and_then(|place| place.server).as_deref());
    }
}
