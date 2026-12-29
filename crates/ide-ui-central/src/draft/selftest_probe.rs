//! What the self-test does with a draft, kept out of its production code.

use super::*;

impl DraftView {
    /// Writes `text` in place of the draft's as typing does.
    pub(crate) fn write(&self, text: &str) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.write(text);
            self.edited();
        }
    }

    /// Throws the draft away as it shows, as agreeing to the question does.
    pub(crate) fn throw_away(&self) {
        let revision = self.ivars().draft.borrow().as_ref().map(|draft| draft.revision);
        if let Some(revision) = revision {
            self.discard(revision);
        }
    }
}
