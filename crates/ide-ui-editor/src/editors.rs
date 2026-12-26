//! The editors open now, as threads, workspaces and tabs name them.

use std::path::{Path, PathBuf};

use ide_ui_common::workspace_host::{AsWorkspace, TabId};
use objc2::DefinedClass;
use objc2::rc::Retained;

use crate::host;
use crate::view::{EditorTextView, State, editors_in, find_editor};

/// The editor of `path` in a tab of `workspace`.
pub fn editor_for(
    cx: &State,
    workspace: &(impl AsWorkspace + ?Sized),
    path: &Path,
) -> Option<Retained<EditorTextView>> {
    editors_in(cx, workspace)
        .into_iter()
        .find(|v| v.document().path() == Some(path) && !is_excerpt(v))
}

pub fn tab_of(view: &EditorTextView) -> Option<TabId> {
    view.ivars().tab.get()
}

/// The texts of the editors of `cx` with unsaved changes to files below `root`, which a project search reads in place of
/// the files.
pub fn unsaved_buffers(cx: &State, root: &Path) -> Vec<(PathBuf, String)> {
    unsaved_texts(cx, root)
        .into_iter()
        .map(|(path, text)| (path, text.to_string()))
        .collect()
}

/// The unsaved texts of the editors of `cx` below `root`, shared with a worker without materializing the whole buffer
/// on the main thread.
pub fn unsaved_texts(cx: &State, root: &Path) -> Vec<(PathBuf, ide_document::Text)> {
    cx.editors()
        .live()
        .iter()
        .filter_map(|view| {
            let document = view.document();
            let path = document.path().filter(|p| document.is_dirty() && p.starts_with(root))?;
            Some((path.to_path_buf(), document.text().clone()))
        })
        .collect()
}

/// The editor of `workspace` that has the keyboard focus, else the one in view.
pub fn focused_editor(cx: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Option<Retained<EditorTextView>> {
    let mine = editors_in(cx, workspace);
    let responder = workspace.as_workspace().window().and_then(|w| w.firstResponder());
    mine.iter()
        .find(|e| {
            responder
                .as_ref()
                .is_some_and(|r| std::ptr::eq(Retained::as_ptr(r).cast::<u8>(), Retained::as_ptr(e).cast::<u8>()))
        })
        .or_else(|| mine.iter().find(|e| !e.isHiddenOrHasHiddenAncestor()))
        .cloned()
}

pub fn tab_title(path: &Path) -> String {
    host::events_host().tab_title(path)
}

/// The path an editor knows the file at `path` by.
pub(crate) fn document_path(path: &Path) -> PathBuf {
    if host::style().canonical_paths {
        ide_ui_common::disk::real_path(path)
    } else {
        path.to_path_buf()
    }
}

pub fn tab_key(path: &Path) -> String {
    document_path(path).to_string_lossy().into_owned()
}

/// Whether `view` is an excerpt, which no tab holds.
pub(crate) fn is_excerpt(view: &EditorTextView) -> bool {
    view.ivars().excerpt.bounds.get().is_some()
}

/// Runs `f` on `view` once the code that is running is done, for a part of the view that code has in use.
pub(crate) fn once_free(view: &EditorTextView, f: impl FnOnce(&EditorTextView) + Send + 'static) {
    let serial = view.serial();
    view.cx().way().soon(move |cx| {
        if let Some(view) = find_editor(cx, serial) {
            f(&view);
        }
    });
}
