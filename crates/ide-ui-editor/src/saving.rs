//! Writing an editor's document to its file. Every write runs on the disk lane, one after the other, so a volume that
//! stops answering holds the lane and not the window: ⌘S returns at once and the editor takes note when the write is
//! done, and closing and quitting go on from the answer, since what follows depends on it. A file of a remote
//! workspace's copy is written on its server, on that workspace's own queue and never on the main thread (E211).

use ide_ui_common::workspace_host::Tabs;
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

use super::{EditorTextView, display_name, indent};
use crate::State;
use crate::util::{later_in_modal_too, main_after, main_in_modal_too, main_on_run_loop, ns};

mod outcome;
mod writes;

use outcome::Refusals;
pub(crate) use outcome::{Failure, Outcome};
pub(crate) use writes::{SaveId, Waiting, Writes};

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

/// What runs on the main thread once a save is over, told how it ended.
pub(crate) type Then = Box<dyn FnOnce(&EditorTextView, Outcome)>;

/// Saves `view` on the disk lane, behind a write of it that still runs, and calls `then` once the file is written or
/// the save is over; `save_as` always asks for a file, at once.
pub(crate) fn save_then(view: &EditorTextView, save_as: bool, then: Then) {
    match pick(view, save_as) {
        Some(target) => write_then(view, target, then),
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
fn write_then(view: &EditorTextView, target: Option<PathBuf>, then: Then) {
    let file = &view.ivars().file;
    if file.writes.borrow().is_writing() {
        file.writes.borrow_mut().wait(Waiting { target, then });
        return;
    }
    indent::before_save(view, target.as_deref());
    match begin(view, target.as_deref(), ChangedOnDisk::Refuse) {
        Ok(job) => {
            file.writes.borrow_mut().listen(then);
            write_soon(view, job, target);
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
fn begin(view: &EditorTextView, target: Option<&Path>, changed: ChangedOnDisk) -> Result<SaveJob, Outcome> {
    let host = crate::host::disk_host();
    let job = match target {
        Some(path) => view.document().begin_save_as(path.to_path_buf(), host.store(path)),
        None => {
            let store = view.document().path().and_then(|path| host.store(path));
            view.document().begin_save(changed, store)
        }
    };
    job.map_err(|error| {
        failed(view, &error);
        Outcome::Failed(Failure::of(&error))
    })
}

/// Starts the write `job` of `view` to `target`. A lane that refuses it is asked again from a timer for a bounded
/// time, never waited for on the main thread; meanwhile the document stays writing, so later saves keep their order.
fn write_soon(view: &EditorTextView, job: SaveJob, target: Option<PathBuf>) {
    let id = view.ivars().file.writes.borrow_mut().start();
    let serial = view.ivars().serial;
    if let Err((job, why)) = queue_write(serial, id, job, target.clone()) {
        retry(view, id, job, target, Refusals::first(Instant::now(), why));
    }
}

/// Queues the write `id` of the editor `serial` to `target` on its lane; the job back with the reason if the lane
/// refused it.
fn queue_write(
    serial: EditorSerial,
    id: SaveId,
    job: SaveJob,
    target: Option<PathBuf>,
) -> Result<(), (Box<SaveJob>, Refused)> {
    let store = job.store();
    let remote = store.is_some();
    let lane = store.as_deref().map_or(&ide_core::lane::DISK, |store| store.lane());
    let pending = job.clone();
    lane.ask(
        move || job.run(),
        // The run loop, not the main queue: a wait that turns the run loop inside a block of that queue hears it too,
        // as does a quit that waits for this save.
        move |written| main_in_modal_too(move || step(serial, id, target, Step::Written(written, remote))),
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
            let serial = view.ivars().serial;
            main_after(wait, move || step(serial, id, target, Step::Retry(job, refusals)));
        }
        Err(failure) => gave_up(view, id, failure),
    }
}

/// Takes `happened` to the write `id` of the editor `serial` to `target`; nothing if the editor closed, whose callers
/// heard of it then, or if another write of it runs by now.
fn step(serial: EditorSerial, id: SaveId, target: Option<PathBuf>, happened: Step) {
    let cx = crate::state();
    let Some(view) = super::find_editor_in(&cx, serial) else {
        return;
    };
    if !view.ivars().file.writes.borrow().is_running(id) {
        ide_core::diag::report("save", "an answer for a write that no longer runs");
        return;
    }
    match happened {
        Step::Written(written, remote) => written_now(&cx, &view, id, target, written, remote),
        Step::Retry(job, refusals) => {
            if let Err((job, why)) = queue_write(serial, id, *job, target.clone()) {
                retry(&view, id, job, target, refusals.again(why));
            }
        }
    }
}

/// The lane refused the write `id` of `view` for longer than a save waits: the text stays unsaved, the user hears why
/// and so does everyone who waits for the save.
fn gave_up(view: &EditorTextView, id: SaveId, failure: Failure) {
    if view.ivars().file.writes.borrow_mut().finish(id).is_none() {
        return;
    }
    ended(view, Outcome::Failed(failure));
    let detail = failure.refusal_text();
    // A modal alert inside a block of the main queue would hold up every other block until it closes.
    main_on_run_loop(move || {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            warn(mtm, t("Sichern fehlgeschlagen"), detail);
        }
    });
}

/// The write `id` of `view`, an editor of `cx`, is done.
fn written_now(
    cx: &State,
    view: &EditorTextView,
    id: SaveId,
    target: Option<PathBuf>,
    written: Option<Result<Saved, SaveError>>,
    remote: bool,
) {
    let Some(again) = view.ivars().file.writes.borrow_mut().finish(id) else {
        return;
    };
    let Some(outcome) = finish(cx, view, target, written, remote) else {
        if again {
            view.ivars().file.writes.borrow_mut().again();
        }
        return;
    };
    ended(view, outcome);
    // A ⌘S while a write that failed ran was answered by its failure, which the user was told.
    if again && outcome.written() && view.document().is_dirty() {
        save_soon(view, false);
    }
}

/// A write of `view` is over with `outcome`: unless another one runs, those that started it hear of it, and the saves
/// that waited for it begin, or share a lane or server out of reach, which they would only meet again.
fn ended(view: &EditorTextView, outcome: Outcome) {
    let (thens, waiting) = view.ivars().file.writes.borrow_mut().release();
    let refused = matches!(outcome, Outcome::Failed(Failure::Overloaded | Failure::Unavailable));
    for save in waiting {
        if refused {
            answer(view, save.then, outcome);
        } else if save.target.is_none() && !view.document().is_dirty() {
            answer(view, save.then, Outcome::Written);
        } else {
            write_then(view, save.target, save.then);
        }
    }
    for then in thens {
        answer(view, then, outcome);
    }
    crate::on_disk::written(view.cx(), view);
}

/// Takes what the write of `view`, an editor of `cx`, to `target` brought, on the server where `remote`: how the save
/// ended, or `None` when it goes on with a write that overwrites a file changed on disk.
fn finish(
    cx: &State,
    view: &EditorTextView,
    target: Option<PathBuf>,
    written: Option<Result<Saved, SaveError>>,
    remote: bool,
) -> Option<Outcome> {
    match written {
        Some(Ok(done)) => {
            let version = done.version();
            let taken = view.document_mut().end_save(done);
            if taken {
                crate::local_history::record(version);
            }
            saved(cx, view, target.as_deref());
            Some(Outcome::Written)
        }
        Some(Err(SaveError::ChangedOnDisk)) if remote => {
            // The copy holds the file there by now, which the conflict bar offers as it does a change on disk (E211).
            crate::on_disk::look(cx, view, crate::on_disk::Look::Changed);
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
            match begin(view, None, ChangedOnDisk::Overwrite) {
                Ok(job) => {
                    write_soon(view, job, None);
                    None
                }
                Err(outcome) => Some(outcome),
            }
        }
        Some(Err(error)) => {
            failed(view, &error);
            Some(Outcome::Failed(Failure::of(&error)))
        }
        None => {
            warn(
                view.mtm(),
                t("Sichern fehlgeschlagen"),
                t("Das Schreiben der Datei ist abgebrochen."),
            );
            Some(Outcome::Failed(Failure::Aborted))
        }
    }
}

fn failed(view: &EditorTextView, error: &SaveError) {
    warn(view.mtm(), t("Sichern fehlgeschlagen"), &error.explain());
}

fn saved(cx: &State, view: &EditorTextView, new_path: Option<&Path>) {
    super::update_dirty(view);
    super::recovery::saved(cx, view);
    super::conflict::saved(view);
    crate::encoding::saved(view);
    if let (Some(path), Some(workspace)) = (new_path, view.workspace()) {
        if let Some(tab) = view.ivars().tab.get() {
            workspace.set_tab_title(tab, &super::tab_title(path));
            workspace.rekey_tab(tab, Some(super::tab_key(path)));
        }
        let language = ide_document::syntax::Language::detect(Some(path), "");
        view.document_mut().set_language(language);
        super::highlight::recolor_all(view);
        crate::structure::schedule(view);
        crate::lsp::opened(view);
        indent::configure(view);
        super::changes::reload(view, true);
        crate::markdown::refresh_bar(view);
    }
    crate::lsp::saved(view);
    crate::excerpt::saved(view);
    if let (Some(path), Some(workspace)) = (view.document().path().map(Path::to_path_buf), view.workspace()) {
        crate::host::events_host().saved(workspace.id(), &path, new_path.is_some());
    }
}

/// Asks for the file to save to, offering the document's own name and folder, else the project's folder.
fn ask_path(view: &EditorTextView) -> Option<PathBuf> {
    let panel = NSSavePanel::savePanel(view.mtm());
    let own = view.document().path().map(Path::to_path_buf);
    #[cfg(feature = "selftest")]
    let own = take_offered().or(own);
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
