//! Reading on `READS`, apart from the writes on `DISK`, what an editor needs from a file: the main thread waits a frame
//! at most, so a slow volume never holds it up; what comes later is taken when it comes, and what wanted the editor of
//! a file gets it then.

use std::path::{Path, PathBuf};

use dispatch2::MainThreadBound;
use ide_core::lane::{Answer, READS, Refused};
use ide_core::signpost;
use ide_document::{Charset, DiskFound, Document};
use ide_ui_common::workspace_host::{AsWorkspace, Files, Workspace};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};

use crate::conflict;
use crate::view::{EditorTextView, State};

/// Reads `path` in the encoding the user chose for it, if any.
pub(crate) fn read_file(path: &Path, charset: Option<Charset>) -> std::io::Result<Document> {
    let _interval = signpost::begin(signpost::name!("open read"));
    Document::open_as(path, charset)
}

/// The read of the file at `path` as opening it does, for a thread that may wait.
pub fn read_of(path: PathBuf) -> impl FnOnce() -> std::io::Result<Document> + Send + 'static {
    let charset = crate::host::disk_host().charset(&path);
    move || read_file(&path, charset)
}

/// The document a read brought; one that never answered counts as interrupted.
pub(crate) fn finished(document: Option<std::io::Result<Document>>) -> std::io::Result<Document> {
    document.unwrap_or_else(|| Err(std::io::ErrorKind::Interrupted.into()))
}

/// Runs `then` with the editor of `path` in `workspace`: now, or once its tab opens after its read.
pub(crate) fn with_opened(
    cx: &State,
    workspace: &Workspace,
    path: &Path,
    then: impl FnOnce(&EditorTextView) + 'static,
) {
    let Err(then) = crate::host::copies_host().when_restored(workspace.id(), path, Box::new(then)) else {
        return;
    };
    if let Err(then) = cx.editor().reads.wait(workspace.id(), path, then)
        && let Some(view) = crate::editors::editor_for(cx, workspace, path)
    {
        then(&view);
    }
}

/// Takes what changed in the file of `view`, then runs `then` with it: now if the look at the file is quick, else
/// once it is done, if the editor is still open. A look the text or a save overtook begins again, and one while a write
/// of the editor runs waits for its end.
pub(super) fn take_disk(view: &EditorTextView, then: impl FnOnce(&EditorTextView) + 'static) {
    let file = &view.ivars().file;
    if file.writes.borrow().is_writing() {
        file.writes.borrow_mut().listen(Box::new(move |view, _| {
            if crate::view::find_editor(view.cx(), view.ivars().serial).is_some() {
                take_disk(view, then);
            }
        }));
        return;
    }
    let Some(look) = view.document().disk_look() else {
        return then(view);
    };
    let bound = |then| MainThreadBound::new((Weak::from(view), then), view.mtm());
    match READS.ask_within(crate::util::BUDGET, move || look.run()) {
        Ok(Answer::Now(found)) => follow(view, looked(found), then),
        Ok(Answer::Later(pending)) => {
            let waiting = bound(then);
            pending.then(move |found| {
                crate::util::main_soon(move || {
                    if let Some((view, then)) = still_open(waiting) {
                        follow(&view, looked(found), then);
                    }
                });
            });
        }
        Err(Refused::Full | Refused::Stopped) => {
            let waiting = bound(then);
            crate::util::main_after(crate::util::RETRY, move || {
                if let Some((view, then)) = still_open(waiting) {
                    take_disk(&view, then);
                }
            });
        }
    }
}

/// What a look at a file found; one that failed leaves the text as it is.
fn looked(found: Option<std::io::Result<DiskFound>>) -> Option<DiskFound> {
    match found {
        Some(Ok(found)) => Some(found),
        Some(Err(error)) => {
            ide_core::diag::report("looking at a file", error);
            None
        }
        None => {
            ide_core::diag::report("looking at a file", "the look panicked");
            None
        }
    }
}

fn still_open<F>(waiting: MainThreadBound<(Weak<EditorTextView>, F)>) -> Option<(Retained<EditorTextView>, F)> {
    let (view, then) = waiting.into_inner(MainThreadMarker::new()?);
    Some((view.load()?, then))
}

fn follow(view: &EditorTextView, found: Option<DiskFound>, then: impl FnOnce(&EditorTextView) + 'static) {
    let overtaken = view.ivars().file.writes.borrow().is_writing()
        || found.is_some_and(|found| matches!(conflict::follow(view, found), Err(conflict::Stale)));
    if overtaken {
        take_disk(view, then);
    } else {
        then(view);
    }
}

/// Puts the unsaved texts a restored checkpoint held into their editors, opening in `workspace` the files not open,
/// each as one undoable step that leaves the editor unsaved.
pub fn take_back_buffers(cx: &State, workspace: &(impl AsWorkspace + ?Sized), buffers: Vec<(PathBuf, Vec<u8>)>) {
    let workspace = workspace.as_workspace();
    for (path, bytes) in buffers {
        let Ok(text) = String::from_utf8(bytes) else { continue };
        let apply = move |view: &EditorTextView| {
            take_disk(view, move |view| {
                let changes = view.document_mut().replace_all(&text);
                match changes {
                    Ok(changes) => view.apply_model_changes(&changes),
                    Err(error) => ide_core::diag::report("taking back an unsaved text", error),
                }
                crate::file::update_dirty(view);
            });
        };
        // A checkpoint names the file below its repository's root, which may differ from the editor's by a link, such
        // as `/var` for `/private/var`.
        let (views, held): (Vec<_>, Vec<PathBuf>) = (cx.editors().live().into_iter())
            .filter(|view| !crate::editors::is_excerpt(view))
            .filter_map(|view| {
                let held = view.document().path()?.to_path_buf();
                Some((view, held))
            })
            .unzip();
        if let Some(at) = ide_ui_common::disk::same_place(&path, &held) {
            apply(&views[at]);
        } else {
            workspace.open_file(&path);
            with_opened(cx, &workspace, &path, apply);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_that_never_answered_ends_as_interrupted() {
        let ended = finished(None).err().map(|error| error.kind());
        assert_eq!(ended, Some(std::io::ErrorKind::Interrupted));
    }
}
