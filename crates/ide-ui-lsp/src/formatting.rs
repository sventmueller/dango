//! Formatting jobs, by a language server or Prettier (E322, E330): one per editor, each ended exactly once. A worker
//! plans the formatter's edits on an immutable snapshot of the document's text; the main thread makes them as one
//! undo step only while the editor is still open, the job still its latest and the document still at the snapshot's
//! revision. A job whose document changed meanwhile is dropped rather than rebased, so what the user typed, the
//! cursor and the selection stay exactly as they are.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use ide_document::{Change, Document, EditError, Reformat, ReformatError, Revision, Text};
use ide_lsp::lsp_types::TextEdit;
use splat_i18n::t;

use crate::EditorSerial;
use crate::editor::Editor;
use crate::host as editor;

/// What runs after formatting, such as saving.
pub(crate) type Then = Box<dyn FnOnce(&dyn Editor)>;

/// A running formatting job of one editor.
struct Job {
    id: u64,
    revision: Revision,
    then: Option<Then>,
}

/// A job that ended: the revision it formats and what waited for it.
pub(crate) struct Ended {
    pub(crate) revision: Revision,
    pub(crate) then: Option<Then>,
}

/// The formatting jobs that run, by editor: a server's formatting, Prettier's, or ESLint's fixes before a save.
#[derive(Default)]
pub(crate) struct Formatting {
    jobs: RefCell<HashMap<EditorSerial, Job>>,
}

impl Formatting {
    /// Starts job `id` of the editor `serial` for its text at `revision`, in place of the job that ran: what waited
    /// for that one now waits for this one, before `then`. Whether anything waits for the job.
    pub(crate) fn start(&self, serial: EditorSerial, id: u64, revision: Revision, then: Option<Then>) -> bool {
        let mut jobs = self.jobs.borrow_mut();
        let earlier = jobs.remove(&serial).and_then(|job| job.then);
        let then: Option<Then> = match (earlier, then) {
            (Some(earlier), Some(then)) => Some(Box::new(move |view: &dyn Editor| {
                earlier(view);
                then(view);
            })),
            (earlier, then) => earlier.or(then),
        };
        let waits = then.is_some();
        jobs.insert(serial, Job { id, revision, then });
        waits
    }

    /// Ends job `id` of the editor `serial`; `None` once a later job took its place, its editor closed or it ended.
    pub(crate) fn finish(&self, serial: EditorSerial, id: u64) -> Option<Ended> {
        let mut jobs = self.jobs.borrow_mut();
        if !jobs.get(&serial).is_some_and(|job| job.id == id) {
            return None;
        }
        jobs.remove(&serial).map(|job| Ended {
            revision: job.revision,
            then: job.then,
        })
    }

    /// The editor `serial` closed: its job ends unanswered, and what waited for it, which needs the editor, goes.
    pub(crate) fn forget(&self, serial: EditorSerial) {
        let job = self.jobs.borrow_mut().remove(&serial);
        drop(job);
    }
}

/// Who formats, for what the status bar and the log say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    Server,
    Prettier,
}

impl By {
    fn applying(self) -> &'static str {
        match self {
            By::Server => "applying a server's formatting",
            By::Prettier => "applying Prettier's formatting",
        }
    }

    fn failing(self) -> &'static str {
        match self {
            By::Server => "formatting",
            By::Prettier => "Prettier",
        }
    }
}

/// What a worker made of a formatter's answer.
#[derive(Debug)]
pub(crate) enum Prepared {
    /// The edits that make the formatter's text, planned on the snapshot of the job's revision.
    Plan(Reformat),
    /// Nothing to change, or no answer worth waiting for any longer.
    Nothing,
    /// A failure to show in the status bar.
    Note(String),
    /// A failure only for the log.
    Failed(String),
}

/// The answer a worker owes to one formatting job. Dropped unanswered, as when its thread panics, its lane refuses
/// it or the server drops the request, it answers `Failed`, so what waits for the job still runs.
pub(crate) struct Owed {
    revision: Revision,
    deliver: Option<Box<dyn FnOnce(Prepared) + Send>>,
}

impl Owed {
    /// The answer to job `id` of the editor `serial` at `revision`, which ends the job on the main thread.
    pub(crate) fn new(serial: EditorSerial, id: u64, by: By, revision: Revision) -> Owed {
        Owed::to(revision, move |prepared| {
            ide_ui_common::util::main_soon(move || settle(serial, id, by, prepared));
        })
    }

    /// The answer to a job at `revision`, handed to `deliver`.
    fn to(revision: Revision, deliver: impl FnOnce(Prepared) + Send + 'static) -> Owed {
        Owed {
            revision,
            deliver: Some(Box::new(deliver)),
        }
    }

    /// Hands `prepared` on, once.
    pub(crate) fn answer(mut self, prepared: Prepared) {
        if let Some(deliver) = self.deliver.take() {
            deliver(prepared);
        }
    }

    /// Plans on `text`, the snapshot of the job's revision, the edits that make `formatted` of it, here, and hands
    /// them on; the snapshot and the formatter's text go before the main thread makes the edits.
    pub(crate) fn plan(self, text: Text, formatted: String) {
        let plan = Reformat::plan(&text, self.revision, &formatted);
        drop((text, formatted));
        self.answer(Prepared::Plan(plan));
    }

    /// Plans on `text`, the snapshot of the job's revision, the edits a server's formatting `answer` makes, on the
    /// work lane.
    pub(crate) fn plan_server_edits(self, text: Text, answer: Result<Vec<TextEdit>, ide_lsp::Error>) {
        let edits = match answer {
            Ok(edits) if edits.is_empty() => return self.answer(Prepared::Nothing),
            Ok(edits) => edits,
            Err(error) => return self.answer(Prepared::Failed(error.to_string())),
        };
        let revision = self.revision;
        let _refused_ends_it_as_failed = ide_core::lane::WORK.ask(
            move || {
                let ranges = edits
                    .into_iter()
                    .map(|edit| (ide_lsp::offsets::range(&text, edit.range), edit.new_text))
                    .collect();
                formatted(&text, ranges).map(|new| Reformat::plan(&text, revision, &new))
            },
            move |plan| {
                self.answer(match plan {
                    Some(Some(plan)) => Prepared::Plan(plan),
                    Some(None) => Prepared::Failed("the server's edits lie outside the text".into()),
                    None => Prepared::Failed("planning the edits panicked".into()),
                });
            },
        );
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        if let Some(deliver) = self.deliver.take() {
            deliver(Prepared::Failed("the formatting ended without an answer".into()));
        }
    }
}

/// The text that formatting `edits`, UTF-16 ranges of `text` that do not overlap, make of it, built in one pass over
/// `text`, with the line break that ends `text`, which the HTML server drops unless a setting of its own asks to
/// keep it; `None` when an edit lies outside the text.
pub(crate) fn formatted(text: &Text, edits: Vec<(Range<usize>, String)>) -> Option<String> {
    let mut bytes = Vec::with_capacity(edits.len());
    for (index, (range, new)) in edits.into_iter().enumerate() {
        let start = text.utf16_to_byte(range.start).ok()?;
        let end = text.utf16_to_byte(range.end).ok()?;
        bytes.push((start, index, end, new));
    }
    bytes.sort_by_key(|(start, index, ..)| (*start, *index));
    let rope = text.rope();
    let mut out = String::with_capacity(rope.len_bytes());
    let mut at = 0;
    for (start, _, end, new) in bytes {
        if start > at {
            out.extend(rope.byte_slice(at..start).chunks());
        }
        out.push_str(&new);
        at = at.max(end);
    }
    out.extend(rope.byte_slice(at..).chunks());
    let len = rope.len_bytes();
    let ending = ["\r\n", "\n"]
        .into_iter()
        .find(|ending| len >= ending.len() && text.has_at(len - ending.len()..len, ending));
    if let Some(ending) = ending
        && !out.is_empty()
        && !out.ends_with('\n')
    {
        out.push_str(ending);
    }
    Some(out)
}

/// What ending a job did to the document, before the view follows it.
#[derive(Debug, PartialEq)]
enum Concluded {
    Changed(Vec<Change>),
    Kept,
    /// The document changed since the snapshot; the job's edits were dropped.
    Stale,
    Note(String),
    Failed(String),
    Refused(EditError),
}

/// Makes what `prepared` plans of `document`, if the document is still at the plan's revision.
fn conclude(document: &mut Document, prepared: Prepared) -> Concluded {
    match prepared {
        Prepared::Plan(plan) => match document.apply_reformat(plan) {
            Ok(changes) if changes.is_empty() => Concluded::Kept,
            Ok(changes) => Concluded::Changed(changes),
            Err(ReformatError::Changed) => Concluded::Stale,
            Err(ReformatError::Refused(error)) => Concluded::Refused(error),
        },
        Prepared::Nothing => Concluded::Kept,
        Prepared::Note(note) => Concluded::Note(note),
        Prepared::Failed(why) => Concluded::Failed(why),
    }
}

/// Ends job `id` of the editor `serial` with `prepared` and runs what waited for it; nothing happens once a later job
/// took its place, it ended already or its editor closed.
pub(crate) fn settle(serial: EditorSerial, id: u64, by: By, prepared: Prepared) {
    let Some(view) = editor::find_editor(serial) else {
        return;
    };
    let Some(ended) = crate::state_of(&*view).formatting.finish(serial, id) else {
        return;
    };
    let concluded = conclude(&mut view.document_mut(), prepared);
    match concluded {
        Concluded::Changed(changes) => view.apply_model_changes(&changes),
        Concluded::Kept => {}
        Concluded::Stale if by == By::Prettier => {
            crate::status::note(&*view, t("Ohne Formatieren: der Text hat sich inzwischen geändert"))
        }
        Concluded::Stale => {}
        Concluded::Note(note) => crate::status::note(&*view, &note),
        Concluded::Failed(why) => ide_ui_common::diag::report(by.failing(), why),
        Concluded::Refused(error) => ide_ui_common::diag::report(by.applying(), error),
    }
    if let Some(then) = ended.then {
        then(&*view);
    }
}

#[cfg(test)]
mod tests;
