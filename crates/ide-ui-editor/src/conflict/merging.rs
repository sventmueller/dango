//! The merge the bar offers, compared on the work lane while typing goes on: made only on the text and the file's
//! version it was compared with, else compared again, and dropped once the user or a save settled the change otherwise.

use ide_core::lane::{Answer, Refused, WORK};
use ide_document::{MergeError, Settled};
use ide_ui_common::text_view::EditorSerial;
use objc2::DefinedClass;
use splat_i18n::t;

use super::{State, go_to_conflict, set};
use crate::util::{BUDGET, RETRY, main_after, main_soon};
use crate::view::{EditorTextView, Way, find_editor};

/// Merges the file's changes into the editor's text against the version both started from: a clean merge as one undo
/// step, overlapping changes between conflict markers for the user to settle.
pub(crate) fn merge(view: &EditorTextView) {
    let disk = match &*view.ivars().file.conflict.borrow() {
        Some(State::Changed(disk)) => disk.clone(),
        _ => return,
    };
    let asker = Asker {
        way: view.cx().way(),
        serial: view.ivars().serial,
        asked: next(view),
    };
    let job = view.document().merge_job(disk);
    let (mine, theirs) = (t("deine Fassung"), t("Fassung auf der Platte"));
    match WORK.ask_within(BUDGET, move || job.run(mine, theirs)) {
        Ok(Answer::Now(settled)) => arrived(view, settled),
        Ok(Answer::Later(pending)) => pending.then(move |settled| {
            main_soon(move || asker.with(|view| arrived(view, settled)));
        }),
        Err(Refused::Full | Refused::Stopped) => main_after(RETRY, move || asker.with(merge)),
    }
}

/// Outdates a merge on its way: the change it is about was settled otherwise.
pub(super) fn cancel(view: &EditorTextView) {
    next(view);
}

fn next(view: &EditorTextView) -> u64 {
    let asked = &view.ivars().file.merge_asked;
    asked.set(asked.get() + 1);
    asked.get()
}

/// The editor that asked for a merge, and which of its merges it was.
struct Asker {
    way: Way,
    serial: EditorSerial,
    asked: u64,
}

impl Asker {
    /// Runs `f` with the editor if it is still open and this merge is its latest.
    fn with(self, f: impl FnOnce(&EditorTextView)) {
        if let Some(view) = self.way.with(|cx| find_editor(cx, self.serial)).flatten()
            && view.ivars().file.merge_asked.get() == self.asked
        {
            f(&view);
        }
    }
}

fn arrived(view: &EditorTextView, settled: Option<Settled>) {
    let Some(settled) = settled else {
        ide_core::diag::report("merging a file's change", "the comparison panicked");
        return;
    };
    let current = matches!(&*view.ivars().file.conflict.borrow(), Some(State::Changed(disk)) if settled.merges(disk));
    if !current {
        return merge(view);
    }
    let conflicts = settled.conflicts();
    let made = view.document_mut().settle(settled);
    match made {
        Ok(changes) => {
            view.apply_model_changes(&changes);
            crate::file::update_dirty(view);
            set(view, (conflicts > 0).then_some(State::Marked(conflicts)));
            if conflicts > 0 {
                go_to_conflict(view, true);
            }
        }
        Err(MergeError::Changed) => merge(view),
        Err(MergeError::Refused(error)) => ide_core::diag::report("merging a file's change", format!("{error:?}")),
    }
}
