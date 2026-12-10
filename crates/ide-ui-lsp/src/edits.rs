//! Edits a server asks for, in open editors as one undoable step each, through `apply` for a whole workspace; and the
//! questions a server may ask the user.

use ide_core::LockIgnoringPoison;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dispatch2::MainThreadBound;
use ide_lsp::Reply;
use ide_lsp::lsp_types::{DocumentChangeOperation, DocumentChanges, MessageActionItem, TextEdit, WorkspaceEdit};
use ide_ui_common::alert::{Alert, Role};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSAlertFirstButtonReturn;
use objc2_foundation::{NSFileManager, NSURL};
use splat_i18n::t;

use super::apply::{Failure, StepError};
use crate::LspState;
use crate::editor::Editor;
use crate::host as editor;
use crate::joint::Joint;
use ide_ui_common::util::{guarded, ns};
use ide_ui_common::workspace_host::Workspace;

/// Replaces `edits`, UTF-16 ranges of the text as it is now that do not overlap, as one undoable step that flows into
/// the document model like typing; whether the view took every one.
pub fn apply_text_edits(view: &dyn Editor, edits: Vec<(Range<usize>, String)>) -> bool {
    let Some(storage) = view.storage() else { return false };
    ide_ui_common::text_view::apply_edits(view, &storage, ide_document::back_to_front(edits))
}

/// Applies a server's formatting `edits`, UTF-16 ranges of `view`'s text as it is now, as the characters they
/// change, as one undoable step: a server may replace the whole text to format it, as the CSS server does, which would carry the
/// cursor to its end.
pub(crate) fn apply_formatting(view: &dyn Editor, edits: Vec<(Range<usize>, String)>) {
    let Some(text) = formatted(view.document().text(), edits.clone()) else {
        apply_text_edits(view, edits);
        return;
    };
    let changes = view.document_mut().reformat(&text);
    match changes {
        Ok(changes) => view.apply_model_changes(&changes),
        Err(error) => ide_ui_common::diag::report("applying a server's formatting", error),
    }
}

/// The text that formatting `edits`, UTF-16 ranges of `text` that do not overlap, make of it, with the line break
/// that ends `text`, which the HTML server drops unless a setting of its own asks to keep it; `None` when an edit lies
/// outside the text.
fn formatted(text: &ide_document::Text, edits: Vec<(Range<usize>, String)>) -> Option<String> {
    let old = text.to_string();
    let mut out = old.clone();
    for (range, new) in ide_document::back_to_front(edits) {
        let start = text.utf16_to_byte(range.start).ok()?;
        let end = text.utf16_to_byte(range.end).ok()?;
        out.replace_range(start..end, &new);
    }
    let ending = ["\r\n", "\n"].into_iter().find(|ending| old.ends_with(ending));
    if let Some(ending) = ending
        && !out.is_empty()
        && !out.ends_with('\n')
    {
        out.push_str(ending);
    }
    Some(out)
}

/// `edits` of the protocol as ranges of `view`'s current text.
pub(crate) fn ranges(view: &dyn Editor, edits: &[TextEdit]) -> Vec<(Range<usize>, String)> {
    let document = view.document();
    edits
        .iter()
        .map(|e| (super::text::range(document.text(), e.range), e.new_text.clone()))
        .collect()
}

/// Applies `edit` to the files under `folder` and to every open editor (Review C1), on the disk lane, and tells `done`
/// on the main thread; the closed files it wrote stay open on the servers of `state`.
pub(crate) fn apply_workspace_edit(
    state: &LspState,
    folder: &Path,
    edit: &WorkspaceEdit,
    done: impl FnOnce(Result<(), Failure>) + Send + 'static,
) {
    let not_run = || Failure {
        message: t("Die Änderung des Arbeitsbereichs ließ sich nicht ausführen.").to_string(),
        index: None,
    };
    let joint = MainThreadMarker::new().map(|mtm| {
        let joint = Joint::new(!operates_on_files(edit));
        (
            MainThreadBound::new(joint.clone(), mtm),
            MainThreadBound::new(joint, mtm),
        )
    });
    let (recorded, settled) = joint.unzip();
    let servers =
        MainThreadMarker::new().and_then(|mtm| Some(MainThreadBound::new(super::workspace(state, folder)?, mtm)));
    let wrote = Arc::new(Mutex::new(vec![]));
    let lane_wrote = wrote.clone();
    let (folder, edit) = (folder.to_path_buf(), edit.clone());
    let done = Arc::new(Mutex::new(Some(done)));
    let answer = done.clone();
    let queued = EDITS.ask(
        move || {
            let mut editors = FromLane {
                joint: recorded,
                wrote: lane_wrote,
            };
            super::apply::apply(&folder, &edit, &mut editors)
        },
        move |result| {
            let result = result.unwrap_or_else(|| Err(not_run()));
            ide_ui_common::util::main_soon(move || {
                if let (Some(mtm), Some(joint)) = (MainThreadMarker::new(), &settled) {
                    joint.get(mtm).settle(result.is_ok());
                }
                if let (Some(mtm), Some(servers)) = (MainThreadMarker::new(), &servers) {
                    super::kept::keep(servers.get(mtm), &wrote.lock_ignoring_poison());
                }
                if let Some(done) = answer.lock_ignoring_poison().take() {
                    done(result);
                }
            });
        },
    );
    if queued.is_err()
        && let Some(done) = done.lock_ignoring_poison().take()
    {
        done(Err(not_run()));
    }
}

/// Whether `edit` creates, renames or deletes files, which undo does not take back as a whole.
fn operates_on_files(edit: &WorkspaceEdit) -> bool {
    matches!(
        &edit.document_changes,
        Some(DocumentChanges::Operations(operations))
            if operations.iter().any(|operation| matches!(operation, DocumentChangeOperation::Op(_)))
    )
}

/// Whether `shown`, the path of an editor's file, names `path`, whose symlinks are resolved; also for a file that
/// was just renamed away, whose folder still resolves.
pub(crate) fn names(shown: &Path, path: &Path) -> bool {
    let resolved = shown.canonicalize().ok().or_else(|| {
        let folder = shown.parent()?.canonicalize().ok()?;
        Some(folder.join(shown.file_name()?))
    });
    shown == path || resolved.is_some_and(|resolved| resolved == path)
}

/// The editor that shows the file at `path`, whose symlinks are resolved.
fn editor_at(path: &Path) -> Option<Box<dyn Editor>> {
    editor::all_editors()
        .into_iter()
        .find(|view| view.document().path().is_some_and(|shown| names(shown, path)))
}

/// The app's editors, as a workspace edit reaches them, with the record for undoing the edit as a whole.
struct OpenEditors<'a> {
    joint: Option<&'a Rc<Joint>>,
}

/// Applies workspace edits: their thread waits for the main thread at each open editor, so it is not the disk lane,
/// which the main thread itself waits for when a file closes or the app quits.
static EDITS: ide_core::lane::Lane =
    ide_core::lane::Lane::with_start("ide-workspace-edits", 1, 16, ide_core::priority::user_initiated);

/// The app's editors as the workspace edits' lane reaches them: each question waits for its answer from the main
/// thread.
struct FromLane {
    joint: Option<MainThreadBound<Rc<Joint>>>,
    /// The closed files written, with their text.
    wrote: Arc<Mutex<Vec<(PathBuf, String)>>>,
}

impl FromLane {
    /// The editors as the main thread reaches them.
    fn open(&self, mtm: MainThreadMarker) -> OpenEditors<'_> {
        OpenEditors {
            joint: self.joint.as_ref().map(|joint| joint.get(mtm)),
        }
    }
}

/// What `f` answers on the main thread, for a worker thread that waits for it. A panic there, which the panic hook
/// already reported, unwinds this thread without a second report, so the lane ends the edit as not run instead of
/// carrying on as if no editor showed the file.
fn on_main<R: Send>(f: impl FnOnce(MainThreadMarker) -> R + Send) -> R {
    let mut answer = None;
    dispatch2::DispatchQueue::main().exec_sync(|| {
        answer = MainThreadMarker::new().and_then(|mtm| guarded(None, || Some(f(mtm))));
    });
    answer.unwrap_or_else(|| std::panic::resume_unwind(Box::new("a workspace edit failed on the main thread")))
}

impl super::apply::Editors for FromLane {
    fn version(&self, path: &Path) -> Option<i32> {
        on_main(|mtm| self.open(mtm).version(path))
    }

    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        let this = &*self;
        on_main(|mtm| this.open(mtm).edit(path, edits))
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        let this = &*self;
        on_main(|mtm| this.open(mtm).moved(from, to));
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        OpenEditors { joint: None }.trash(path)
    }

    fn store(&self, path: &Path) -> Option<std::sync::Arc<dyn ide_document::Store>> {
        on_main(|mtm| self.open(mtm).store(path))
    }

    fn written(&mut self, path: &Path, bytes: Option<(Vec<u8>, Vec<u8>)>) {
        if let Some((_, after)) = &bytes
            && let Ok(text) = std::str::from_utf8(after)
        {
            self.wrote
                .lock_ignoring_poison()
                .push((path.to_path_buf(), text.to_string()));
        }
        let this = &*self;
        on_main(move |mtm| this.open(mtm).written(path, bytes));
    }
}

impl super::apply::Editors for OpenEditors<'_> {
    fn version(&self, path: &Path) -> Option<i32> {
        editor_at(path).map(|view| super::version(&*view))
    }

    fn edit(&mut self, path: &Path, edits: &[TextEdit]) -> Option<Result<(), StepError>> {
        let view = editor_at(path)?;
        let refused = || StepError::Refused(path.to_path_buf());
        if view.document().read_only().is_some() {
            return Some(Err(refused()));
        }
        let ranges = ranges(&*view, edits);
        let before = view.document().text().to_string();
        let mut took = false;
        ide_ui_common::util::undo_step(&view, || {
            took = apply_text_edits(&*view, ranges);
            if took && let Some(joint) = self.joint {
                joint.opened(&*view, before);
            }
        });
        Some(if took { Ok(()) } else { Err(refused()) })
    }

    fn written(&mut self, path: &Path, bytes: Option<(Vec<u8>, Vec<u8>)>) {
        if let Some(joint) = self.joint {
            joint.written(path, bytes);
        }
    }

    fn moved(&mut self, from: &Path, to: &Path) {
        for view in editor::all_editors() {
            if view.document().path().is_some_and(|shown| names(shown, from)) {
                view.document_mut().set_path(to.to_path_buf());
                view.path_changed();
            }
        }
    }

    fn trash(&mut self, path: &Path) -> Result<(), StepError> {
        let url = NSURL::fileURLWithPath(&ns(&path.to_string_lossy()));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e| StepError::Trash {
                path: path.to_path_buf(),
                why: e.localizedDescription().to_string(),
            })
    }

    fn store(&self, path: &Path) -> Option<std::sync::Arc<dyn ide_document::Store>> {
        editor::store(path)
    }
}

/// Shows a server's question with its answers as a sheet of the window of `folder`; closing it answers none.
pub(crate) fn ask(
    folder: &Path,
    message: &str,
    actions: Vec<MessageActionItem>,
    reply: Reply<Option<MessageActionItem>>,
) {
    question(folder, message, actions, move |chosen| reply.send(chosen));
}

/// Shows `message` with up to three of `actions` as buttons in a sheet of the window of `folder`; `answered` hears the
/// one chosen, or `None` when the sheet closed otherwise.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn question(
    folder: &Path,
    message: &str,
    actions: Vec<MessageActionItem>,
    answered: impl FnOnce(Option<MessageActionItem>) + 'static,
) {
    let Some(window) = ide_ui_common::workbench::for_project(folder).and_then(Workspace::window) else {
        return;
    };
    let mut alert = Alert::new(window.mtm(), message);
    let shown = actions.len().min(3);
    for action in &actions[..shown] {
        alert = alert.button(&action.title, Role::Plain);
    }
    alert
        .button(t("Schließen"), Role::Plain)
        .sheet(&window, move |response| {
            let chosen = usize::try_from(response - NSAlertFirstButtonReturn)
                .ok()
                .filter(|i| *i < shown)
                .and_then(|i| actions.get(i).cloned());
            answered(chosen);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_in_utf16_make_the_new_text_back_to_front() {
        let text = ide_document::Text::new("a😀b\nc\n");
        let edits = vec![(0..1, "x".into()), (3..4, "yy".into()), (5..5, "z".into())];
        assert_eq!(formatted(&text, edits).as_deref(), Some("x😀yy\nzc\n"));
        assert_eq!(formatted(&text, vec![(0..99, String::new())]), None);
    }

    #[test]
    fn formatting_keeps_the_line_break_that_ends_the_text() {
        let whole = |text: &str, new: &str| {
            let text = ide_document::Text::new(text);
            let all = 0..text.to_string().encode_utf16().count();
            formatted(&text, vec![(all, new.to_string())])
        };
        assert_eq!(whole("<p>\n</p>\n", "<p></p>").as_deref(), Some("<p></p>\n"));
        assert_eq!(whole("<p>\r\n</p>\r\n", "<p></p>").as_deref(), Some("<p></p>\r\n"));
        assert_eq!(whole("<p>\n</p>", "<p></p>").as_deref(), Some("<p></p>"));
        assert_eq!(whole("\n", "").as_deref(), Some(""));
    }
}
