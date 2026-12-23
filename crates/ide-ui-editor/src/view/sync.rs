//! The document and its view in step. The document owns the text: every edit of the view goes into it and every change
//! of it into the view, each told apart by the document's revision, and what follows the text hears of both. An editor
//! whose view shows another revision, and one that a panic in a callback left half way, takes the document's text anew
//! (Review B9).

use std::cell::Cell;

use ide_document::{Change, Document, Edit, Revision};
use objc2::DefinedClass;
use objc2_app_kit::NSTextStorage;
use objc2_foundation::NSRange;

use super::EditorTextView;
use crate::followers::{self, FOLLOWERS};
use crate::resync::Step;
use crate::util::{FlagGuard, OnDrop, ns};
use crate::{fold, multi, undo_step, vim};

/// How an editor's view stands to its document.
pub(crate) struct Sync {
    /// The document's revision whose text the view shows.
    shown: Cell<Revision>,
    /// Whether the editor waits to be put back in step (Review B9).
    recovery: crate::resync::Recovery,
}

impl Sync {
    /// The state of a view that gets the text of `document` before it follows it.
    pub(super) fn of(document: &Document) -> Sync {
        Sync {
            shown: Cell::new(document.revision()),
            recovery: crate::resync::Recovery::default(),
        }
    }
}

impl EditorTextView {
    /// What an AppKit callback of the editor does, with `fallback` if a bug in it panics; the editor then puts itself
    /// back in step on the next turn of the run loop.
    pub(super) fn guarded<R>(&self, fallback: R, f: impl FnOnce() -> R) -> R {
        self.ivars().sync.recovery.guarded(fallback, f, || self.ask_resync())
    }

    fn ask_resync(&self) {
        self.later(objc2::sel!(ideResync), 0.0);
    }

    /// Puts the view, its document and everything that follows them back in step, if a panic asked for it.
    pub(super) fn resync_due(&self) {
        let cx = self.cx();
        if crate::find_editor_in(cx, self.ivars().serial).is_none() {
            return;
        }
        let failed = self.ivars().sync.recovery.resync(
            || self.string().to_string() != self.document().text().to_string(),
            followers::restarting(FOLLOWERS),
            |step| match step {
                Step::ShowDocument => self.show_document(),
                Step::Restart(follower) => follower.restart(self),
            },
        );
        if !failed.is_empty() {
            ide_core::diag::report("putting an editor back in step", format!("{failed:?} panicked"));
        }
    }

    /// Puts the document's whole text into the view, without the folds and further carets that sat on the old one.
    fn show_document(&self) {
        multi::clear(self);
        fold::unfold_all(self);
        let text = self.document().text().to_string();
        let _applying = FlagGuard::raise(&self.ivars().applying);
        self.setString(&ns(&text));
        self.ivars().sync.shown.set(self.document().revision());
    }

    /// Whether the view shows the document's current text, as far as the revision it took last and the lengths tell.
    fn in_step(&self) -> bool {
        let document = self.document();
        self.ivars().sync.shown.get() == document.revision()
            && self
                .storage()
                .is_some_and(|storage| storage.length() == document.text().len_utf16())
    }

    /// Has the view take the document's text anew on the next turn, as it shows another one.
    fn drifted(&self, what: &str) {
        ide_core::diag::report("editor out of step with its document", what);
        self.ivars().sync.recovery.ask(|| self.ask_resync());
    }

    pub(super) fn follow_edit(&self, storage: &NSTextStorage, range: NSRange, delta: isize) {
        // Made in another revision's text, the edit would land in the wrong place of the document.
        if self.ivars().sync.shown.get() != self.document().revision() {
            self.drifted("an edit of an older text");
            return;
        }
        let old_length = usize::try_from(isize::try_from(range.length).unwrap_or(0) - delta).unwrap_or(0);
        let text = storage.string().substringWithRange(range).to_string();
        let edit = Edit {
            range_utf16: range.location..range.location + old_length,
            text,
        };
        let change = self.ivars().document.borrow_mut().apply(edit);
        match change {
            Ok(change) => {
                self.ivars().sync.shown.set(change.revision);
                followers::follow(FOLLOWERS, self, std::slice::from_ref(&change));
                if !self.in_step() {
                    self.drifted("the lengths differ after an edit");
                }
            }
            Err(error) => self.drifted(&format!("{error:?}")),
        }
    }

    /// Makes `changes` of the model in the view, as one undoable step.
    pub fn apply_model_changes(&self, changes: &[Change]) {
        vim::before_model_change(self);
        self.apply_changes(changes);
    }

    /// Makes changes Vim made in the view, as an undo step of their own or of the insert pass that is open.
    pub(crate) fn apply_vim_changes(&self, changes: &[Change]) {
        self.apply_changes(changes);
    }

    fn apply_changes(&self, changes: &[Change]) {
        let Some(last) = changes.last() else { return };
        if follows(self.ivars().sync.shown.get(), changes) && self.make(changes) {
            self.ivars().sync.shown.set(last.revision);
        }
        followers::follow(FOLLOWERS, self, changes);
        if !self.in_step() {
            self.drifted("the view did not take the document's changes");
        }
    }

    /// Makes `changes` in the storage as one undoable step; whether it took all of them.
    fn make(&self, changes: &[Change]) -> bool {
        let Some(storage) = self.storage() else { return false };
        let _applying = FlagGuard::raise(&self.ivars().applying);
        // AppKit refuses every change of a view that is not editable, also the file's own to a read-only text.
        let editable = self.isEditable();
        if !editable {
            self.setEditable(true);
        }
        let _editable = OnDrop::new(|| {
            if !editable {
                self.setEditable(false);
            }
        });
        let mut made = true;
        undo_step(self, || {
            made = changes.iter().all(|change| {
                let range = NSRange::new(change.utf16.start, change.utf16.end - change.utf16.start);
                let text = ns(&change.text);
                let taken = self.shouldChangeTextInRange_replacementString(range, Some(&text));
                if taken {
                    storage.replaceCharactersInRange_withString(range, &text);
                    self.didChangeText();
                }
                taken
            });
        });
        made
    }
}

/// Whether `changes`, made one after the other, start at the text of revision `shown`.
fn follows(shown: Revision, changes: &[Change]) -> bool {
    changes
        .iter()
        .zip(shown.get() + 1..)
        .all(|(change, revision)| change.revision.get() == revision)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_of_the_very_text_shown_go_into_the_view() {
        let mut document = Document::untitled("text");
        let shown = document.revision();
        let changes: Vec<Change> = ["a", "b"]
            .into_iter()
            .map(|text| {
                let edit = Edit {
                    range_utf16: 0..0,
                    text: text.into(),
                };
                document.apply(edit).unwrap()
            })
            .collect();
        assert!(follows(shown, &changes));
        assert!(!follows(shown, &changes[1..]), "one change was missed");
        assert!(!follows(document.revision(), &changes), "they were made already");
        assert!(follows(shown, &[]));
    }
}
