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
