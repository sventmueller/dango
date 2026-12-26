//! What becomes of an editor's unsaved text as it closes: saved first, or given up with its copy against a crash.

use std::rc::Rc;

use objc2::DefinedClass;

use crate::view::{EditorTextView, State};
use crate::{recovery, saving};

/// Whether something may close: now, not at all, or once saves are over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    /// It may close once the saves the user asked for, or those an editor began on its own, are over.
    Later,
}

/// What a close that answered `Later` does once the saves are over, told whether every file was written.
pub type Again = Rc<dyn Fn(bool)>;

/// Saves `view` for a close, which `again` takes up once the file is written and nothing is left unsaved.
pub(crate) fn save_for(view: &EditorTextView, again: &Again) -> Answer {
    let again = Rc::clone(again);
    saving::save_then(
        view,
        false,
        Box::new(move |view, outcome| again(outcome.written() && !view.document().is_dirty())),
    );
    Answer::Later
}

/// The user let the text of `view`, an editor of `cx`, go: a close that asks again once another editor saved lets it
/// close at once unless they typed on, and a save the editor began on its own does not write it anymore.
pub(crate) fn give_up(cx: &State, view: &EditorTextView) {
    recovery::discard(cx, view);
    let revision = view.document().revision();
    view.ivars().file.given_up.set(Some(revision));
    crate::auto_save::withdraw(view);
}

/// Whether the user gave up the text of `view` as it is now.
pub(crate) fn is_given_up(view: &EditorTextView) -> bool {
    view.ivars().file.given_up.get() == Some(view.document().revision())
}
