//! What the self-test reads from and does with the conversation, kept out of its production code.

use super::card::CardView;
use super::*;

impl HubView {
    /// The texts of the entries that show, each entry's in one string; what stands in their place while there are none.
    pub(crate) fn texts(&self) -> Vec<String> {
        let Some(ui) = self.ivars().ui.get() else {
            return Vec::new();
        };
        if let Some(instead) = &*ui.instead.borrow() {
            return vec![crate::probe::words(instead)];
        }
        let shown = self.ivars().shown.borrow();
        shown.iter().map(|shown| crate::probe::words(&shown.view)).collect()
    }

    /// What stands around the message field.
    pub(crate) fn notes(&self) -> String {
        let ui = self.ivars().ui.get();
        ui.map(|ui| crate::probe::words(&ui.message)).unwrap_or_default()
    }

    /// Writes `text` into the message field and sends it as Return does.
    pub(crate) fn send(&self, text: &str) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.message.send_as_user(text);
        }
    }

    /// Attaches the file at `path` to the message; whether the button for that can be used.
    pub(crate) fn attach(&self, path: std::path::PathBuf) -> bool {
        let ui = self.ivars().ui.get();
        ui.is_some_and(|ui| ui.message.attach_as_user(path))
    }

    /// How many attachments wait in the message field.
    pub(crate) fn attached(&self) -> usize {
        self.ivars().ui.get().map_or(0, |ui| ui.message.attached())
    }

    /// Empties the message field; whether it shows its placeholder then.
    pub(crate) fn clear(&self) -> bool {
        (self.ivars().ui.get()).is_some_and(|ui| ui.message.clear())
    }

    /// Presses the button beside the message field.
    pub(crate) fn press(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.message.press();
        }
    }

    /// The last card that shows.
    pub(crate) fn last_card(&self) -> Option<Retained<CardView>> {
        let shown = self.ivars().shown.borrow();
        shown.iter().rev().find_map(|shown| shown.card.clone())
    }
}
