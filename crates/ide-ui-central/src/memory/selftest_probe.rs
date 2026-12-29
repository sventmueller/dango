//! What the self-test reads from and does with the sheet, kept out of its production code.

use super::*;

impl MemorySheet {
    /// Writes a note as the user does: with the button for a new one, its field and "Sichern".
    pub(crate) fn note_down(&self, text: &str) {
        self.edit(Some(Piece::New));
        if let Some(editor) = &*self.ivars().editor.borrow() {
            editor.setString(&ns(text));
        }
        self.save();
    }

    /// Deletes the note that reads `text`, as agreeing to the question does; whether there is one.
    pub(crate) fn forget(&self, text: &str) -> bool {
        let note = {
            let shown = self.ivars().shown.borrow();
            let notes = shown.memory.as_ref().map(|memory| memory.notes.as_slice());
            let found = notes.unwrap_or_default().iter().find(|note| note.text == text);
            found.map(|note| note.id.clone())
        };
        let is_there = note.is_some();
        if let Some(note) = note {
            self.change(Call::DeleteNote { note });
        }
        is_there
    }

    /// Searches everything that was said for `text`.
    pub(crate) fn search_history(&self, text: &str) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.parts.setSelectedSegment(1);
            ui.search.setStringValue(&ns(text));
        }
        self.ivars().shown.borrow_mut().search = text.to_owned();
        self.turn(Part::History);
    }

    pub(crate) fn done(&self) {
        self.close();
    }
}
