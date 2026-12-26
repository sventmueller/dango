//! Edits a server asks for, in open editors as one undoable step each, through `apply` for a whole workspace; and the
//! questions a server may ask the user.

use ide_core::LockIgnoringPoison;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dispatch2::MainThreadBound;
use ide_lsp::lsp_types::{DocumentChangeOperation, DocumentChanges, MessageActionItem, TextEdit, WorkspaceEdit};
use ide_lsp::workspace_edit::{self, Failure};
use ide_lsp::{Reply, Server};
use ide_ui_common::alert::{Alert, Role};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSAlertFirstButtonReturn;
use splat_i18n::t;

use crate::LspState;
use crate::editor::Editor;
use crate::held::commands::Asked;
use crate::held::joint::Joint;
use crate::servers::workspace;
use ide_ui_common::workspace_host::Workspace;

mod lane;

/// Replaces `edits`, UTF-16 ranges of the text as it is now that do not overlap, as one undoable step that flows into
/// the document model like typing; whether the view took every one.
pub fn apply_text_edits(view: &dyn Editor, edits: Vec<(Range<usize>, String)>) -> bool {
    let Some(storage) = view.storage() else { return false };
    ide_ui_common::text_view::apply_edits(view, &storage, ide_document::back_to_front(edits))
}

/// `edits` of the protocol as ranges of `view`'s current text.
pub(crate) fn ranges(view: &dyn Editor, edits: &[TextEdit]) -> Vec<(Range<usize>, String)> {
    let document = view.document();
    edits
        .iter()
        .map(|e| (ide_lsp::offsets::range(document.text(), e.range), e.new_text.clone()))
        .collect()
}

/// Applies a server's `edit` to the files under `folder` and to every open editor off the main thread, as long as
/// servers may run for `folder` where it `needs_trust`, and hands `done` on the main thread the record its undo goes
/// back by, for taking it back; the closed files it wrote stay open on the servers of `state`. Where the server was
/// `asked` for it, a file whose text changed since stops an edit that names no version.
pub(crate) fn apply_kept(
    state: &LspState,
    folder: &Path,
    edit: &WorkspaceEdit,
    needs_trust: bool,
    asked: Option<Asked>,
    done: impl FnOnce(Result<(), Failure>, Option<Rc<Joint>>) + Send + 'static,
) {
    let not_run = || Failure {
        message: t("Die Änderung des Arbeitsbereichs ließ sich nicht ausführen.").to_string(),
        index: None,
    };
    let joint = MainThreadMarker::new().map(|mtm| {
        let joint = Joint::new(!operates_on_files(edit));
        state.joints.add(&joint);
        (
            MainThreadBound::new(joint.clone(), mtm),
            MainThreadBound::new(joint, mtm),
        )
    });
    let (recorded, settled) = joint.unzip();
    let servers = MainThreadMarker::new().and_then(|mtm| Some(MainThreadBound::new(workspace(state, folder)?, mtm)));
    let wrote = Arc::new(Mutex::new(vec![]));
    let lane_wrote = wrote.clone();
    let (way, folder, edit) = (state.way(), folder.to_path_buf(), edit.clone());
    let done = Arc::new(Mutex::new(Some(done)));
    let answer = done.clone();
    let queued = lane::EDITS.ask(
        move || {
            let mut editors = lane::FromLane::new(folder.clone(), needs_trust, recorded, lane_wrote, asked);
            workspace_edit::apply(&folder, &edit, &mut editors)
        },
        move |result| {
            let result = result.unwrap_or_else(|| Err(not_run()));
            ide_ui_common::util::main_soon(move || {
                let joint = MainThreadMarker::new()
                    .zip(settled.as_ref())
                    .map(|(mtm, joint)| joint.get(mtm).clone());
                if let Some(joint) = &joint {
                    joint.settle(result.is_ok());
                }
                if let (Some(mtm), Some(servers)) = (MainThreadMarker::new(), &servers) {
                    way.with(|state| crate::kept::keep(state, servers.get(mtm), &wrote.lock_ignoring_poison()));
                }
                if let Some(done) = answer.lock_ignoring_poison().take() {
                    done(result, joint);
                }
            });
        },
    );
    if queued.is_err()
        && let Some(done) = done.lock_ignoring_poison().take()
    {
        done(Err(not_run()), None);
    }
}

/// `server` is about to be sent a command, whose edit comes back as `workspace/applyEdit`; what `command_over`
/// takes.
pub(crate) fn command_sent(state: &LspState, server: &Server) -> Arc<()> {
    state.commands.borrow_mut().sent(server.clone(), Asked::now())
}

/// The command `running` was answered; from any thread, behind the edits that came before.
pub(crate) fn command_over(running: Arc<()>) {
    ide_ui_common::util::main_soon(move || drop(running));
}

/// Whether `edit` creates, renames or deletes files, which undo does not take back as a whole.
fn operates_on_files(edit: &WorkspaceEdit) -> bool {
    matches!(
        &edit.document_changes,
        Some(DocumentChanges::Operations(operations))
            if operations.iter().any(|operation| matches!(operation, DocumentChangeOperation::Op(_)))
    )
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
