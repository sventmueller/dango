//! Reading on the disk lane what an editor needs from a file: the main thread waits a frame at most, so a slow volume
//! never holds it up; what comes later is taken when it comes, and what wanted the editor of a file gets it then.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_core::lane::{Answer, DISK};
use ide_core::signpost;
use ide_document::{DiskCheck, Document};
use ide_ui_common::workspace_host::{Tabs, Workspace, WorkspaceId};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};

use super::opening::opened;
use super::{EditorTextView, State, conflict};
use crate::host::Then;

/// How long the main thread waits for a read, a frame at 120 Hz: an answer within it opens the tab at once, as
/// callers that use the editor right after opening expect.
const BUDGET: Duration = Duration::from_millis(8);

/// The files whose read for a tab still runs, with what waits for their editor.
#[derive(Default)]
pub(crate) struct Reads {
    running: RefCell<Vec<Read>>,
}

struct Read {
    window: WorkspaceId,
    path: PathBuf,
    waiting: Vec<Then>,
}

impl Reads {
    fn is_running(&self, window: WorkspaceId, path: &Path) -> bool {
        self.running
            .borrow()
            .iter()
            .any(|r| r.window == window && r.path == path)
    }

    fn start(&self, window: WorkspaceId, path: PathBuf) {
        self.running.borrow_mut().push(Read {
            window,
            path,
            waiting: Vec::new(),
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

    /// Ends the read of `path` in `window`, with what waited for it.
    fn finish(&self, window: WorkspaceId, path: &Path) -> Vec<Then> {
        let mut running = self.running.borrow_mut();
        let at = running.iter().position(|r| r.window == window && r.path == path);
        at.map(|at| running.remove(at).waiting).unwrap_or_default()
    }
}

/// Reads `path` on the disk lane and opens its tab: now if the read is quick, else once it is done. A second open
/// while the read runs starts no second one, so the file still gets one document (E24).
pub(super) fn open(cx: &State, workspace: &Workspace, path: &Path, font_size: f64, preview: bool) {
    let window = workspace.id();
    let reads = &cx.editor().reads;
    if reads.is_running(window, path) {
        return;
    }
    let read = path.to_path_buf();
    let answer = DISK.ask_within(BUDGET, move || {
        let _interval = signpost::begin(signpost::name!("open read"));
        Document::open(&read)
    });
    match answer {
        Ok(Answer::Now(document)) => opened(workspace, path, finished(document), font_size, preview),
        Ok(Answer::Later(pending)) => {
            reads.start(window, path.to_path_buf());
            let path = path.to_path_buf();
            pending.then(move |document| {
                crate::util::main_soon(move || open_late(window, &path, finished(document), font_size, preview));
            });
        }
        Err(_) => opened(workspace, path, Document::open(path), font_size, preview),
    }
}

fn finished(document: Option<std::io::Result<Document>>) -> std::io::Result<Document> {
    document.unwrap_or_else(|| Err(std::io::ErrorKind::Interrupted.into()))
}

fn open_late(window: WorkspaceId, path: &Path, document: std::io::Result<Document>, font_size: f64, preview: bool) {
    let Some(workspace) = Workspace::open(window) else {
        return;
    };
    let cx = crate::state();
    let waiting = cx.editor().reads.finish(window, path);
    if !workspace.select_tab(&path.to_string_lossy()) {
        opened(&workspace, path, document, font_size, preview);
    }
    if let Some(view) = editor_in(&cx, &workspace, path) {
        for then in waiting {
            then(&view);
        }
    }
}

/// Runs `then` with the editor of `path` in `workspace`: now, or once its tab opens after its read.
pub(crate) fn with_opened(workspace: &Workspace, path: &Path, then: impl FnOnce(&EditorTextView) + 'static) {
    let Err(then) = crate::host::host().when_restored(workspace.id(), path, Box::new(then)) else {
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
        .find(|v| v.document().path() == Some(path))
}

/// Takes what changed in the file of `view`, then runs `then` with it: now if the look at the file is quick, else
/// once it is done, if the editor is still open.
pub(super) fn take_disk(view: &EditorTextView, then: impl FnOnce(&EditorTextView) + Send + 'static) {
    let Some(probe) = view.document().disk_probe() else {
        return then(view);
    };
    let look = probe.clone();
    match DISK.ask_within(BUDGET, move || look.check()) {
        Ok(Answer::Now(check)) => follow(view, check.and_then(Result::ok), then),
        Ok(Answer::Later(pending)) => {
            let editor = MainThreadBound::new(Weak::from(view), view.mtm());
            pending.then(move |check| {
                crate::util::main_soon(move || {
                    if let Some(view) = MainThreadMarker::new().and_then(|mtm| editor.get(mtm).load()) {
                        follow(&view, check.and_then(Result::ok), then);
                    }
                });
            });
        }
        Err(_) => follow(view, probe.check().ok(), then),
    }
}

fn follow(view: &EditorTextView, check: Option<DiskCheck>, then: impl FnOnce(&EditorTextView)) {
    if let Some(check) = check {
        conflict::follow(view, check);
    }
    then(view);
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
        assert!(!reads.is_running(one, path));
        assert!(
            reads.wait(one, path, then()).is_err(),
            "no read runs, so the caller runs it now"
        );
        reads.start(one, path.to_path_buf());
        assert!(reads.is_running(one, path));
        assert!(!reads.is_running(two, path), "the read is the window's own");
        assert!(reads.wait(one, path, then()).is_ok());
        assert!(reads.wait(one, path, then()).is_ok());
        assert!(reads.wait(two, path, then()).is_err());
        assert_eq!(reads.finish(one, path).len(), 2);
        assert!(!reads.is_running(one, path));
        assert!(reads.finish(one, path).is_empty());
    }

    #[test]
    fn a_read_that_never_answered_ends_as_interrupted() {
        let ended = finished(None).err().map(|error| error.kind());
        assert_eq!(ended, Some(std::io::ErrorKind::Interrupted));
    }
}
