//! Reading on `READS`, apart from the writes on `DISK`, what an editor needs from a file: the main thread waits a frame
//! at most, so a slow volume never holds it up; what comes later is taken when it comes, and what wanted the editor of
//! a file gets it then.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_core::lane::{Answer, READS};
use ide_core::signpost;
use ide_document::{Charset, DiskFound, Document};
use ide_ui_common::workspace_host::{Tabs, Workspace, WorkspaceId};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};

use super::opening::opened;
use super::{EditorTextView, State, conflict};
use crate::host::Then;

/// How long the main thread waits for a read, a frame at 120 Hz: an answer within it opens the tab at once, as
/// callers that use the editor right after opening expect.
pub(crate) const BUDGET: Duration = Duration::from_millis(8);

/// How long a read the full lane refused waits before it asks again, and how often it asks before it gives up.
pub(crate) const RETRY: Duration = Duration::from_millis(50);
const RETRIES: u32 = 100;

/// The files whose read for a tab still runs, with what waits for their editor.
#[derive(Default)]
pub(crate) struct Reads {
    running: RefCell<Vec<Read>>,
}

struct Read {
    window: WorkspaceId,
    path: PathBuf,
    waiting: Vec<Then>,
    kept: bool,
}

impl Reads {
    /// Whether the read of `path` in `window` runs; an open that is no preview's while it runs keeps the tab it opens.
    fn join(&self, window: WorkspaceId, path: &Path, preview: bool) -> bool {
        let mut running = self.running.borrow_mut();
        let Some(read) = running.iter_mut().find(|r| r.window == window && r.path == path) else {
            return false;
        };
        read.kept |= !preview;
        true
    }

    fn start(&self, window: WorkspaceId, path: PathBuf, preview: bool) {
        self.running.borrow_mut().push(Read {
            window,
            path,
            waiting: Vec::new(),
            kept: !preview,
        });
    }

    /// Queues `then` for the editor of `path` in `window` if its read runs; gives it back otherwise.
    fn wait(&self, window: WorkspaceId, path: &Path, then: Then) -> Result<(), Then> {
        let mut running = self.running.borrow_mut();
        match running.iter_mut().find(|r| r.window == window && r.path == path) {
            Some(read) => {
                read.waiting.push(then);
                Ok(())
            }
            None => Err(then),
        }
    }

    /// Ends the read of `path` in `window`, with what waited for it and whether its tab is to be kept.
    fn finish(&self, window: WorkspaceId, path: &Path) -> (Vec<Then>, bool) {
        let mut running = self.running.borrow_mut();
        let at = running.iter().position(|r| r.window == window && r.path == path);
        at.map(|at| running.remove(at))
            .map_or((Vec::new(), false), |read| (read.waiting, read.kept))
    }
}

/// Reads `path` on the read lane and opens its tab: now if the read is quick, else once it is done. A second open
/// while the read runs starts no second one, so the file still gets one document (E24).
pub(super) fn open(cx: &State, workspace: &Workspace, path: &Path, font_size: f64, preview: bool) {
    let window = workspace.id();
    let reads = &cx.editor().reads;
    if reads.join(window, path, preview) {
        return;
    }
    let read = path.to_path_buf();
    let charset = crate::host::disk_host().charset(path);
    match READS.ask_within(BUDGET, move || read_file(&read, charset)) {
        Ok(Answer::Now(document)) => opened(workspace, path, finished(document), font_size, preview),
        Ok(Answer::Later(pending)) => {
            reads.start(window, path.to_path_buf(), preview);
            let path = path.to_path_buf();
            pending.then(move |document| arrived(window, path, document, font_size));
        }
        Err(_) => {
            reads.start(window, path.to_path_buf(), preview);
            read_later(window, path.to_path_buf(), font_size, 0);
        }
    }
}

/// Reads `path` in the encoding the user chose for it, if any (E346).
pub(crate) fn read_file(path: &Path, charset: Option<Charset>) -> std::io::Result<Document> {
    let _interval = signpost::begin(signpost::name!("open read"));
    Document::open_as(path, charset)
}

fn arrived(window: WorkspaceId, path: PathBuf, document: Option<std::io::Result<Document>>, font_size: f64) {
    crate::util::main_soon(move || open_late(window, &path, finished(document), font_size));
}

/// Asks the read lane again for the read of `path` that it refused for being full, never reading on the main thread;
/// after `RETRIES` the open ends as an interrupted read.
fn read_later(window: WorkspaceId, path: PathBuf, font_size: f64, tries: u32) {
    crate::util::main_after(RETRY, move || {
        let read = path.clone();
        let late = path.clone();
        let charset = crate::host::disk_host().charset(&path);
        let queued = READS.ask(
            move || read_file(&read, charset),
            move |document| arrived(window, late, document, font_size),
        );
        match queued {
            Ok(()) => {}
            Err(_) if tries < RETRIES => read_later(window, path, font_size, tries + 1),
            Err(_) => open_late(window, &path, finished(None), font_size),
        }
    });
}

fn finished(document: Option<std::io::Result<Document>>) -> std::io::Result<Document> {
    document.unwrap_or_else(|| Err(std::io::ErrorKind::Interrupted.into()))
}

fn open_late(window: WorkspaceId, path: &Path, document: std::io::Result<Document>, font_size: f64) {
    let Some(workspace) = Workspace::open(window) else {
        return;
    };
    let cx = crate::state();
    let (waiting, kept) = cx.editor().reads.finish(window, path);
    if !workspace.select_tab(&path.to_string_lossy()) {
        opened(&workspace, path, document, font_size, !kept);
    }
    if let Some(view) = editor_in(&cx, &workspace, path) {
        for then in waiting {
            then(&view);
        }
    }
}

/// Runs `then` with the editor of `path` in `workspace`: now, or once its tab opens after its read.
pub(crate) fn with_opened(workspace: &Workspace, path: &Path, then: impl FnOnce(&EditorTextView) + 'static) {
    let Err(then) = crate::host::copies_host().when_restored(workspace.id(), path, Box::new(then)) else {
        return;
    };
    let cx = crate::state();
    if let Err(then) = cx.editor().reads.wait(workspace.id(), path, then)
        && let Some(view) = editor_in(&cx, workspace, path)
    {
        then(&view);
    }
}

fn editor_in(cx: &State, workspace: &Workspace, path: &Path) -> Option<Retained<EditorTextView>> {
    super::editors_in(cx, workspace)
        .into_iter()
        .find(|v| v.document().path() == Some(path) && !crate::excerpt::is_excerpt(v))
}

/// Takes what changed in the file of `view`, then runs `then` with it: now if the look at the file is quick, else
/// once it is done, if the editor is still open. A look the text or a save overtook begins again, and one while a write
/// of the editor runs waits for its end.
pub(super) fn take_disk(view: &EditorTextView, then: impl FnOnce(&EditorTextView) + 'static) {
    let file = &view.ivars().file;
    if file.writes.borrow().is_writing() {
        file.writes.borrow_mut().listen(Box::new(move |view, _| {
            if super::find_editor_in(view.cx(), view.ivars().serial).is_some() {
                take_disk(view, then);
            }
        }));
        return;
    }
    let Some(look) = view.document().disk_look() else {
        return then(view);
    };
    let bound = |then| MainThreadBound::new((Weak::from(view), then), view.mtm());
    match READS.ask_within(BUDGET, move || look.run()) {
        Ok(Answer::Now(found)) => follow(view, found.and_then(Result::ok), then),
        Ok(Answer::Later(pending)) => {
            let waiting = bound(then);
            pending.then(move |found| {
                crate::util::main_soon(move || {
                    if let Some((view, then)) = still_open(waiting) {
                        follow(&view, found.and_then(Result::ok), then);
                    }
                });
            });
        }
        Err(_) => {
            let waiting = bound(then);
            crate::util::main_after(RETRY, move || {
                if let Some((view, then)) = still_open(waiting) {
                    take_disk(&view, then);
                }
            });
        }
    }
}

fn still_open<F>(waiting: MainThreadBound<(Weak<EditorTextView>, F)>) -> Option<(Retained<EditorTextView>, F)> {
    let (view, then) = waiting.into_inner(MainThreadMarker::new()?);
    Some((view.load()?, then))
}

fn follow(view: &EditorTextView, found: Option<DiskFound>, then: impl FnOnce(&EditorTextView) + 'static) {
    let overtaken = view.ivars().file.writes.borrow().is_writing()
        || found.is_some_and(|found| conflict::follow(view, found).is_err());
    if overtaken {
        take_disk(view, then);
    } else {
        then(view);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn then() -> Then {
        Box::new(|_| {})
    }

    #[test]
    fn what_waits_for_a_running_read_comes_with_its_end_and_nothing_waits_for_one_that_does_not_run() {
        let reads = Reads::default();
        let (one, two) = (WorkspaceId::new(1), WorkspaceId::new(2));
        let path = Path::new("/tmp/notes.md");
        assert!(!reads.join(one, path, true));
        assert!(
            reads.wait(one, path, then()).is_err(),
            "no read runs, so the caller runs it now"
        );
        reads.start(one, path.to_path_buf(), true);
        assert!(reads.join(one, path, true));
        assert!(!reads.join(two, path, true), "the read is the window's own");
        assert!(reads.wait(one, path, then()).is_ok());
        assert!(reads.wait(one, path, then()).is_ok());
        assert!(reads.wait(two, path, then()).is_err());
        let (waiting, kept) = reads.finish(one, path);
        assert_eq!((waiting.len(), kept), (2, false));
        assert!(!reads.join(one, path, true));
        assert!(reads.finish(one, path).0.is_empty());
    }

    #[test]
    fn an_open_that_is_no_previews_while_the_read_runs_keeps_the_tab() {
        let reads = Reads::default();
        let window = WorkspaceId::new(1);
        let path = Path::new("/tmp/index.html");
        reads.start(window, path.to_path_buf(), true);
        assert!(
            reads.join(window, path, false),
            "the double click starts no second read"
        );
        assert!(reads.join(window, path, true));
        assert!(
            reads.finish(window, path).1,
            "a later single click does not make it a preview again"
        );
        reads.start(window, path.to_path_buf(), false);
        assert!(reads.finish(window, path).1);
    }

    #[test]
    fn a_read_that_never_answered_ends_as_interrupted() {
        let ended = finished(None).err().map(|error| error.kind());
        assert_eq!(ended, Some(std::io::ErrorKind::Interrupted));
    }
}
