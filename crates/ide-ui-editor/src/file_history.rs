//! "Verlauf der Datei" (E567) in the editor's context menu: the app opens the commits that changed the file in a tab.

use std::path::PathBuf;

use ide_ui_common::workspace_host::WorkspaceId;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::NSMenuItem;
use splat_i18n::t;

use crate::util::ns;
use crate::view::EditorTextView;

/// The entry of the context menu, where the app can show the file's history.
pub(crate) fn context_items(view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
    let offered =
        place(view).is_some_and(|(workspace, path)| crate::host::events_host().offers_file_history(workspace, &path));
    if !offered {
        return Vec::new();
    }
    // SAFETY: A new item with a title, an action the editor answers and no key equivalent.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(view.mtm()),
            &ns(t("Verlauf der Datei")),
            Some(sel!(ideShowFileHistory:)),
            &ns(""),
        )
    };
    vec![item]
}

pub(crate) fn show(view: &EditorTextView) {
    if let Some((workspace, path)) = place(view) {
        crate::host::events_host().show_file_history(workspace, &path);
    }
}

/// The workspace and the file of `view`; `None` for a text without a file of its own.
fn place(view: &EditorTextView) -> Option<(WorkspaceId, PathBuf)> {
    let path = view.document().path()?.to_path_buf();
    Some((view.workspace()?.id(), path))
}
