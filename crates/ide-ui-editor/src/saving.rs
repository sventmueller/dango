//! Writing an editor's document to its file. Every write runs on the disk lane, one after the other, so a volume that
//! stops answering holds the lane and not the window: ⌘S returns at once and the editor takes note when the write is
//! done, and closing and quitting go on from the answer, since what follows depends on it. A file of a remote
//! workspace's copy is written on its server, on that workspace's own queue and never on the main thread (E211).

use std::path::{Path, PathBuf};
use std::time::Instant;

use ide_core::explain::Explain;
use ide_core::lane::Refused;
use ide_document::{ChangedOnDisk, SaveError, SaveJob, Saved};
use ide_ui_common::alert::{confirm, warn};
use ide_ui_common::text_view::EditorSerial;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
use splat_i18n::{t, tf};

use crate::indent;
use crate::util::{display_name, later_in_modal_too, main_after, main_in_modal_too, main_on_run_loop, ns};
use crate::view::Saved as Then;
use crate::view::{EditorTextView, State};

use crate::held::outcome::Refusals;
pub(crate) use crate::held::outcome::{Failure, Outcome};
pub(crate) use crate::held::writes::{Manner, SaveId, Waiting};

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

/// Saves `view` on the disk lane, behind a write of it that still runs, and calls `then` once the file is written or
/// the save is over; `save_as` always asks for a file, at once.
pub(crate) fn save_then(view: &EditorTextView, save_as: bool, then: Then) {
    match pick(view, save_as) {
        Some(target) => write_then(view, target, Manner::Asked, then),
        None => answer(view, then, Outcome::Cancelled),
    }
}

/// Saves `view` as ⌘S does: the write runs on the disk lane, and the editor takes note when it is done.
pub(crate) fn save_soon(view: &EditorTextView, save_as: bool) {
    if !save_as && view.ivars().file.writes.borrow_mut().again() {
        return;
    }
    save_then(view, save_as, Box::new(|_, _| {}));
}

/// Saves `view` as ⌘S does, formatted before where its language server does that.
pub(crate) fn save_formatted(view: &EditorTextView) {
    once_formatted(view, |view| save_soon(view, false));
}

/// Runs `then` once the language server formatted `view`, at once where none does.
pub(crate) fn once_formatted(view: &EditorTextView, then: impl FnOnce(&EditorTextView) + 'static) {
    #[cfg(feature = "lsp")]
    {
        let editor = objc2::rc::Weak::from(view);
        crate::lsp::save(
            view,
            Box::new(move |_| {
                if let Some(view) = editor.load() {
                    then(&view);
                }
            }),
        );
    }
    #[cfg(not(feature = "lsp"))]
    then(view);
}

/// Writes `view` to its own file on its own, in `manner`, while no other write of it runs: nothing opens a
/// dialog, a file changed or deleted elsewhere stays as it is, and the status bar says why a save failed.
pub(crate) fn save_automatically(view: &EditorTextView, manner: Manner) {
    write_then(view, None, manner, Box::new(|_, _| {}));
}

/// Reports the write of `view` its owner took back before its lane began it.
pub(crate) fn withdrawn(view: &EditorTextView) {
    ended(view, Outcome::Cancelled);
}

/// Calls `then` once the running write of `view` is over.
pub(crate) fn once_over(view: &EditorTextView, then: Then) {
    view.ivars().file.writes.borrow_mut().listen(then);
}

/// Has the saves of `view` wait until `let_go`, once no write of it runs, and tells `then`,
/// unless that says that nobody waits for it any more.
#[cfg(feature = "lsp")]
pub(crate) fn hold(view: &EditorTextView, then: Box<dyn FnOnce() -> bool>) {
    let held = view.ivars().file.writes.borrow_mut().hold();
    if held {
        if !then() {
            let_go(view);
        }
    } else {
        once_over(view, Box::new(move |view, _| hold(view, then)));
    }
}

/// The saves of `view` that `hold` made wait begin.
pub(crate) fn let_go(view: &EditorTextView) {
    let held = view.ivars().file.writes.borrow_mut().let_go();
    if held {
        ended(view, Outcome::Cancelled);
    }
}

/// The editor `view` closes: whoever still waits for a save of it hears that it was aborted.
pub(crate) fn closed(view: &EditorTextView) {
    let thens = view.ivars().file.writes.borrow_mut().close();
    for then in thens {
        answer(view, then, Outcome::Failed(Failure::Aborted));
    }
}

/// The file to save to: `Some` with a new one the user picked, `None` for the document's own; `None` outside when the
/// user cancelled the pick.
#[expect(clippy::option_option, reason = "cancelled, the document's own file, or a new one")]
fn pick(view: &EditorTextView, save_as: bool) -> Option<Option<PathBuf>> {
    if save_as || view.document().path().is_none() {
        Some(Some(ask_path(view)?))
    } else {
        Some(None)
    }
}

/// Writes `view` to `target`, or to its own file for `None`, once no other write of it runs.
fn write_then(view: &EditorTextView, target: Option<PathBuf>, manner: Manner, then: Then) {
    let file = &view.ivars().file;
    if file.writes.borrow().is_writing() {
        file.writes.borrow_mut().wait(Waiting { target, then });
        return;
    }
    if manner != Manner::Pause {
        let tidied = indent::tidying(view, target.as_deref());
        if !tidied.is_empty() {
            crate::editing::apply(view, tidied);
        }
    }
    let changed = if manner.is_automatic() {
        ChangedOnDisk::RefuseGone
    } else {
        ChangedOnDisk::Refuse
    };
    match begin(view, target.as_deref(), changed, manner) {
        Ok(job) => {
            file.writes.borrow_mut().listen(then);
            write_soon(view, job, target, manner);
        }
        Err(outcome) => answer(view, then, outcome),
    }
}

/// Calls `then` once the run loop is done with what it handles now, so a caller never hears of its save before it
/// returned.
fn answer(view: &EditorTextView, then: Then, outcome: Outcome) {
    let mtm = view.mtm();
    let view = Retained::from(view);
    later_in_modal_too(mtm, move || then(&view, outcome));
}

/// The job that writes `view` to `target`; how the save ended, which the user was told, if there is none.
fn begin(
    view: &EditorTextView,
    target: Option<&Path>,
    changed: ChangedOnDisk,
    manner: Manner,
) -> Result<SaveJob, Outcome> {
    let host = crate::host::disk_host();
    let job = match target {
        Some(path) => view.document().begin_save_as(path.to_path_buf(), host.store(path)),
        None => {
            let store = view.document().path().and_then(|path| host.store(path));
            view.document().begin_save(changed, store)
        }
    };
    job.map_err(|error| {
        failed(view, manner, &error.explain());
        Outcome::Failed(Failure::of(&error))
    })
}

/// Starts the write `job` of `view` to `target`. A lane that refuses it is asked again from a timer for a bounded
/// time, never waited for on the main thread; meanwhile the document stays writing, so later saves keep their order.
fn write_soon(view: &EditorTextView, job: SaveJob, target: Option<PathBuf>, manner: Manner) {
    let id = view.ivars().file.writes.borrow_mut().start(manner);
    if let Err((job, why)) = queue_write(view, id, job, target.clone()) {
        retry(view, id, job, target, Refusals::first(Instant::now(), why));
    }
}

/// Queues the write `id` of `view` to `target` on its lane; the job back with the reason if the lane refused it.
fn queue_write(
    view: &EditorTextView,
    id: SaveId,
    job: SaveJob,
    target: Option<PathBuf>,
) -> Result<(), (Box<SaveJob>, Refused)> {
    let store = job.store();
    let remote = store.is_some();
    let lane = store.as_deref().map_or(&ide_core::lane::DISK, |store| store.lane());
    let pending = job.clone();
    let (serial, way) = (view.ivars().serial, view.cx().way());
    let claim = view.ivars().file.writes.borrow().claim.clone();
    lane.ask(
        move || claim.take().then(|| job.run()),
        move |written| {
            if matches!(written, Some(None)) {
                return;
            }
            // The run loop, not the main queue: a wait that turns the run loop inside a block of that queue hears it
            // too, as does a quit that waits for this save.
            main_in_modal_too(move || {
                way.with(|cx| step(cx, serial, id, target, Step::Written(written.flatten(), remote)));
            });
        },
    )
    .map_err(|why| (Box::new(pending), why))
}

/// What happened to a write of an editor, heard on the main thread.
enum Step {
    /// The lane ran it, on the server where `remote`; `None` if it panicked.
    Written(Option<Result<Saved, SaveError>>, bool),
    /// It is time to ask the lane again for the job it refused.
    Retry(Box<SaveJob>, Refusals),
}

/// Asks the lane again for the refused write `id` of `view` after the wait `refusals` calls for, or ends the save once
/// they used up its patience.
fn retry(view: &EditorTextView, id: SaveId, job: Box<SaveJob>, target: Option<PathBuf>, refusals: Refusals) {
    match refusals.next(Instant::now()) {
        Ok(wait) => {
            let (serial, way) = (view.ivars().serial, view.cx().way());
            main_after(wait, move || {
                way.with(|cx| step(cx, serial, id, target, Step::Retry(job, refusals)));
            });
        }
        Err(failure) => gave_up(view, id, failure),
    }
}

/// Takes `happened` to the write `id` of the editor `serial` of `cx` to `target`; nothing if the editor closed, whose callers
/// heard of it then, or if another write of it runs by now.
fn step(cx: &State, serial: EditorSerial, id: SaveId, target: Option<PathBuf>, happened: Step) {
    let Some(view) = crate::view::find_editor(cx, serial) else {
        return;
    };
    if !view.ivars().file.writes.borrow().is_running(id) {
        ide_core::diag::report("save", "an answer for a write that no longer runs");
        return;
    }
    match happened {
        Step::Written(written, remote) => written_now(&view, id, target, written, remote),
        Step::Retry(job, refusals) => {
            if let Err((job, why)) = queue_write(&view, id, *job, target.clone()) {
                retry(&view, id, job, target, refusals.again(why));
            }
        }
    }
}

/// The lane refused the write `id` of `view` for longer than a save waits: the text stays unsaved, the user hears why
/// and so does everyone who waits for the save.
fn gave_up(view: &EditorTextView, id: SaveId, failure: Failure) {
    let Some(again) = view.ivars().file.writes.borrow_mut().finish(id) else {
        return;
    };
    let manner = told_as(view, again, failure);
    ended(view, Outcome::Failed(failure));
    let detail = failure.refusal_text();
    if manner.is_automatic() {
        failed(view, manner, detail);
        return;
    }
    // A modal alert inside a block of the main queue would hold up every other block until it closes.
    main_on_run_loop(move || {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            warn(mtm, t("Sichern fehlgeschlagen"), detail);
        }
    });
}

/// How the user hears that the last write of `view` failed: as of a save they asked for where ⌘S came `again` while it
/// ran, or where one that waits for it meets the same `failure`.
fn told_as(view: &EditorTextView, again: bool, failure: Failure) -> Manner {
    let writes = view.ivars().file.writes.borrow();
    if again || failure.is_shared() && !writes.waiting.is_empty() {
        Manner::Asked
    } else {
        writes.manner
    }
}

/// The write `id` of `view` is done.
fn written_now(
    view: &EditorTextView,
    id: SaveId,
    target: Option<PathBuf>,
    written: Option<Result<Saved, SaveError>>,
    remote: bool,
) {
    let Some(again) = view.ivars().file.writes.borrow_mut().finish(id) else {
        return;
    };
    let as_it_is = view.ivars().file.writes.borrow().manner == Manner::Pause;
    let Some(outcome) = finish(view, target, written, remote, again) else {
        if again {
            view.ivars().file.writes.borrow_mut().again();
        }
        return;
    };
    ended(view, outcome);
    // A ⌘S while a write that failed ran was answered by its failure, which the user was told; one after a pause left out
    // what ⌘S does beside writing.
    if again && outcome.written() && (as_it_is || view.document().is_dirty()) {
        save_soon(view, false);
    }
}

/// A write of `view` is over with `outcome`: unless another one runs, those that started it hear of it, and the saves
/// that waited for it begin, or share a lane or server out of reach, which they would only meet again.
fn ended(view: &EditorTextView, outcome: Outcome) {
    let (thens, waiting) = view.ivars().file.writes.borrow_mut().release();
    let refused = matches!(outcome, Outcome::Failed(failure) if failure.is_shared());
    for save in waiting {
        if refused {
            answer(view, save.then, outcome);
        } else if save.target.is_none() && !view.document().is_dirty() {
            answer(view, save.then, Outcome::Written);
        } else {
            write_then(view, save.target, Manner::Asked, save.then);
        }
    }
    for then in thens {
        answer(view, then, outcome);
    }
    view.parts().writes_ended(view);
}

/// Takes what the write of `view` to `target` brought, on the server where `remote`, with ⌘S pressed `again` while it
/// ran: how the save ended, or `None` when it goes on with a write that overwrites a file changed on disk.
fn finish(
    view: &EditorTextView,
    target: Option<PathBuf>,
    written: Option<Result<Saved, SaveError>>,
    remote: bool,
    again: bool,
) -> Option<Outcome> {
    let manner = view.ivars().file.writes.borrow().manner;
    match written {
        Some(Ok(done)) => {
            let version = done.version();
            let taken = view.document_mut().end_save(done);
            if taken {
                let automatic = manner.is_automatic() && !again;
                crate::local_history::record(if automatic { version.automatic() } else { version });
            }
            view.ivars().file.unsaved_because.take();
            view.parts().saved(view, target.as_deref(), manner);
            Some(Outcome::Written)
        }
        Some(Err(SaveError::ChangedOnDisk)) if manner.is_automatic() && !again => {
            failed(view, manner, t("Die Datei wurde außerhalb geändert oder gelöscht."));
            view.parts().changed_on_disk(view);
            Some(Outcome::Failed(Failure::Stale))
        }
        Some(Err(SaveError::ChangedOnDisk)) if remote => {
            // The copy holds the file there by now, which the conflict bar offers as it does a change on disk.
            view.parts().changed_on_disk(view);
            Some(Outcome::Failed(Failure::Stale))
        }
        Some(Err(SaveError::ChangedOnDisk)) => {
            let name = view.document().path().map(display_name).unwrap_or_default();
            let agreed = confirm(
                view.mtm(),
                &tf("„{}“ wurde inzwischen außerhalb geändert.", &[&name]),
                t("Sichern überschreibt diese Änderungen."),
                t("Überschreiben"),
            );
            if !agreed {
                return Some(Outcome::Cancelled);
            }
            match begin(view, None, ChangedOnDisk::Overwrite, Manner::Asked) {
                Ok(job) => {
                    write_soon(view, job, None, Manner::Asked);
                    None
                }
                Err(outcome) => Some(outcome),
            }
        }
        Some(Err(error)) => {
            let failure = Failure::of(&error);
            failed(view, told_as(view, again, failure), &error.explain());
            Some(Outcome::Failed(failure))
        }
        None => {
            let manner = told_as(view, again, Failure::Aborted);
            failed(view, manner, t("Das Schreiben der Datei ist abgebrochen."));
            Some(Outcome::Failed(Failure::Aborted))
        }
    }
}

/// The user hears `why` the text of `view` stays unsaved, in a dialog where they asked for the save and else in the
/// status bar, which says it again when they come back to the editor.
fn failed(view: &EditorTextView, manner: Manner, why: &str) {
    if !manner.is_automatic() {
        warn(view.mtm(), t("Sichern fehlgeschlagen"), why);
        return;
    }
    let text = tf("Nicht automatisch gesichert: {}", &[why]);
    crate::status::note(view, &text);
    view.ivars().file.unsaved_because.replace(Some(text));
}

/// Asks for the file to save to, offering the document's own name and folder, else the project's folder.
fn ask_path(view: &EditorTextView) -> Option<PathBuf> {
    let panel = NSSavePanel::savePanel(view.mtm());
    let own = view.document().path().map(Path::to_path_buf);
    #[cfg(feature = "selftest")]
    let own = take_offered(view.cx()).or(own);
    let folder = own
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .or_else(|| view.workspace().and_then(|c| c.project_root()));
    if let Some(folder) = folder {
        panel.setDirectoryURL(Some(&objc2_foundation::NSURL::fileURLWithPath(&ns(
            &folder.to_string_lossy()
        ))));
    }
    if let Some(name) = own.as_deref().and_then(Path::file_name) {
        panel.setNameFieldStringValue(&ns(&name.to_string_lossy()));
    }
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel
        .URL()
        .and_then(|url| url.path())
        .map(|p| PathBuf::from(p.to_string()))
}

/// Whether the menu item `item` saves, which an editor always can: `Some(true)` for "Sichern" and "Sichern unter …",
/// `None` for any other item.
pub(crate) fn validate(item: &objc2_app_kit::NSMenuItem) -> Option<bool> {
    let action = item.action()?;
    (action == objc2::sel!(ideSave:) || action == objc2::sel!(ideSaveAs:)).then_some(true)
}
