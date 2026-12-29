//! What the self-test reads of the Automation panel and does with it.

use super::*;

impl AutomationPanel {
    /// Every text the panel's page shows.
    pub(crate) fn texts(&self) -> Vec<String> {
        self.views()
            .map(|views| crate::probe::texts_in(&views.page))
            .unwrap_or_default()
    }

    /// Presses "Automation hinzufügen".
    pub(crate) fn press_add(&self) {
        self.add();
    }

    /// Opens the first row titled `title`; whether there is one.
    pub(crate) fn open_titled(&self, title: &str) -> bool {
        let subject = (self.ivars().rows.borrow().iter())
            .find(|row| row.title == title)
            .map(|row| row.subject.clone());
        if let Some(subject) = &subject {
            self.open(subject);
        }
        subject.is_some()
    }
}

impl AutomationPanel {
    /// Shows the automation `name` as one that waits for the user, until the panel reads the list again.
    pub(crate) fn mark_waiting(&self, name: &str) {
        if let Some(listed) = self.ivars().listed.borrow_mut().as_mut() {
            let mut entries = listed.automations.iter_mut();
            if let Some(entry) = entries.find(|entry| entry.automation.name == name) {
                entry.waits = true;
            }
        }
        self.draw();
    }

    /// Presses "Bestätigen …" of the first row that waits; whether there is one.
    pub(crate) fn press_agree(&self) -> bool {
        let rows = self.ivars().rows.borrow();
        let place = rows.iter().position(|row| matches!(row.subject, Subject::Agree(_)));
        drop(rows);
        let (Some(place), Some(views)) = (place, self.views()) else {
            return false;
        };
        let set = objc2_foundation::NSIndexSet::indexSetWithIndex(place);
        views.table.selectRowIndexes_byExtendingSelection(&set, false);
        self.ask_to_agree(None);
        true
    }
}

impl AutomationPanel {
    pub(crate) fn template_sheet(&self) -> Option<Retained<TemplateSheet>> {
        self.ivars().template.borrow().clone()
    }
}
