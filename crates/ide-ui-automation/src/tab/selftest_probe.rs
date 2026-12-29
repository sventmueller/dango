//! What the self-test reads of an automation's tab and does with it.

use ide_ui_common::util::ns;

use super::*;
use crate::draft::Kind;

impl AutomationTab {
    pub(crate) fn is_filled(&self) -> bool {
        self.ivars().form.borrow().is_some()
    }

    /// Fills the form as a user does, with the kind of work, the name and the text; whether it took them.
    pub(crate) fn fill_in(&self, kind: Kind, name: &str, text: &str) -> bool {
        let picked = {
            let form = self.ivars().form.borrow();
            let Some(form) = form.as_ref() else { return false };
            form.name.setStringValue(&ns(name));
            form.text.setString(&ns(text));
            form.pick(kind)
        };
        self.edited();
        picked && self.unsaved()
    }

    pub(crate) fn press_save(&self) {
        self.save();
    }

    pub(crate) fn press_run(&self) {
        self.run(false);
    }
}

impl Form {
    fn pick(&self, kind: Kind) -> bool {
        let at = self.kinds().iter().position(|offered| *offered == kind);
        if let Some(at) = at.and_then(|at| isize::try_from(at).ok()) {
            self.kind.selectItemAtIndex(at);
        }
        at.is_some()
    }
}

/// The self-test's way through the services of the tab.
impl AutomationTab {
    /// Whether the server's services came and the form lists them.
    pub(crate) fn knows_services(&self) -> bool {
        self.ivars().services.borrow().is_some()
    }

    /// Picks the server's model whose title holds `title`; whether there is one.
    pub(crate) fn pick_model(&self, title: &str) -> bool {
        self.pick(title, |form| &form.services.model)
    }

    /// Picks the agent of that name for the work with services; whether there is one.
    pub(crate) fn pick_limited(&self, name: &str) -> bool {
        self.pick(name, |form| &form.services.agent)
    }

    fn pick(&self, title: &str, menu: impl Fn(&Form) -> &objc2_app_kit::NSPopUpButton) -> bool {
        let picked = self.ivars().form.borrow().as_ref().is_some_and(|form| {
            let menu = menu(form);
            let titles = menu.itemTitles();
            let place = titles.iter().position(|one| one.to_string().contains(title));
            if let Some(place) = place.and_then(|place| isize::try_from(place).ok()) {
                menu.selectItemAtIndex(place);
            }
            place.is_some()
        });
        self.edited();
        picked
    }

    /// Presses "Quelle hinzufügen …", or "Schritt hinzufügen …" for a `step`.
    pub(crate) fn press_add_use(&self, step: bool) {
        use crate::services::Purpose;
        self.open_use(if step { Purpose::Step } else { Purpose::Source }, None, None);
    }

    /// The sheet of a use, while it shows.
    pub(crate) fn sheet(&self) -> Option<Retained<objc2_app_kit::NSWindow>> {
        self.ivars().sheet.borrow().as_ref()?.window()
    }

    pub(crate) fn type_in_sheet(&self, argument: &str, value: &str) -> bool {
        let sheet = self.ivars().sheet.borrow();
        sheet.as_ref().is_some_and(|sheet| sheet.type_in(argument, value))
    }

    /// Takes what the sheet set up; false while it does not know the action yet.
    pub(crate) fn finish_sheet(&self) -> bool {
        let sheet = self.ivars().sheet.borrow().clone();
        sheet.is_some_and(|sheet| sheet.press_done())
    }

    /// Scrolls to the sources and steps, or back to the top.
    pub(crate) fn scroll_to_services(&self, there: bool) {
        self.layoutSubtreeIfNeeded();
        if let Some(form) = self.ivars().form.borrow().as_ref() {
            let view: &NSView = if there { &form.services.column } else { &form.name };
            view.scrollRectToVisible(view.bounds());
        }
    }

    /// Shows the automation as one that waits for the user, until the tab reads it again.
    pub(crate) fn mark_waiting(&self) {
        let id = self.ivars().id.clone();
        if let Some(listed) = self.ivars().listed.borrow_mut().as_mut() {
            let mut entries = listed.automations.iter_mut();
            if let Some(entry) = entries.find(|entry| entry.automation.id == id) {
                entry.waits = true;
            }
        }
        self.arrange();
        self.draw_history();
    }
}

/// The self-test's way through a trial and a source that starts the run.
impl AutomationTab {
    pub(crate) fn pick_connection(&self, name: &str) -> bool {
        let sheet = self.ivars().sheet.borrow().clone();
        sheet.is_some_and(|sheet| sheet.pick_connection(name))
    }

    pub(crate) fn pick_action(&self, name: &str) -> bool {
        let sheet = self.ivars().sheet.borrow().clone();
        sheet.is_some_and(|sheet| sheet.pick_action(name))
    }

    pub(crate) fn tick_news(&self) -> bool {
        self.ivars()
            .sheet
            .borrow()
            .as_ref()
            .is_some_and(|sheet| sheet.tick_news())
    }

    pub(crate) fn press_on(&self) {
        self.turn(true);
    }

    /// Shows a run that would have sent a text longer than the history shows, until the tab reads its runs.
    pub(crate) fn show_trial(&self) {
        use ide_automations::{Outcome, Sent, SentStep};
        let now = ide_core::clock::now_ms() / 1000;
        let text = "Version 1.2 behebt zwei Fehler, die beim Speichern auftraten. ".repeat(12);
        let step = SentStep {
            connection: "Notizen".into(),
            action: "write_note".into(),
            sent: Sent::Shown,
            why: None,
            text: Some(text),
        };
        let run = Run {
            trial: true,
            steps: vec![step],
            ..Run::started(now - 40).ended(now, Outcome::Done, "RESULT: Version 1.2".into())
        };
        *self.ivars().runs.borrow_mut() = Some(vec![run]);
        self.draw_history();
        self.show_history();
    }
}
