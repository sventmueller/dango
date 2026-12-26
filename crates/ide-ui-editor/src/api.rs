//! What the app asks of its editors: opening, closing and saving them, and taking what changed on disk or in git.

use std::path::{Path, PathBuf};

use ide_document::recovery::RecoveryId;
use ide_ui_common::workspace_host::{AsWorkspace, TabId};
use objc2::DefinedClass;
use objc2::rc::Retained;

use crate::editors::document_path;
use crate::host;
use crate::recovery::QuitCopies;
use crate::unsaved::{Again, Answer};
use crate::view::{EditorTextView, State, editor_of_tab};
use crate::{changes, conflict, container, markdown, on_disk, opening, reading, recovery};

/// Something changed in a `.git` folder below `root`: the change marks of its editors follow the commit.
pub fn git_changed(cx: &State, root: &Path) {
    changes::git_changed(cx, root);
}

/// Opens `path` in an editor tab of `workspace`, or brings its open tab to the front; with `preview` in the
/// workspace's one preview tab, which the next preview replaces until the user edits or keeps it. A file that cannot
/// be read shows an alert.
pub fn open_tab(cx: &State, workspace: &(impl AsWorkspace + ?Sized), path: &Path, font_size: f64, preview: bool) {
    opening::open_tab(cx, &workspace.as_workspace(), &document_path(path), font_size, preview);
}

pub fn new_untitled(cx: &State, workspace: &(impl AsWorkspace + ?Sized), font_size: f64) {
    opening::new_untitled(cx, &workspace.as_workspace(), font_size);
}

/// Opens `path` in `workspace`, or selects its tab, and puts the cursor on line `line` at column `column`, both
/// counted from 1 in characters as compilers print them; a column past the end means the line's end.
pub fn reveal_position(cx: &State, workspace: &(impl AsWorkspace + ?Sized), path: &Path, line: usize, column: usize) {
    opening::reveal_position(cx, &workspace.as_workspace(), &document_path(path), line, column);
}

/// Opens `path` in `workspace`, or selects its tab, and marks `columns`, in UTF-16 code units, of line `line`,
/// counted from 1; `focus` selects them and gives the editor the keyboard focus.
pub fn reveal(
    cx: &State,
    workspace: &(impl AsWorkspace + ?Sized),
    path: &Path,
    line: u64,
    columns: std::ops::Range<usize>,
    focus: bool,
) {
    opening::reveal(
        cx,
        &workspace.as_workspace(),
        &document_path(path),
        line,
        columns,
        focus,
    );
}

/// Runs `then` with the editor of `path` in `workspace`: now, or once its tab opens after its read.
pub fn with_opened(
    cx: &State,
    workspace: &(impl AsWorkspace + ?Sized),
    path: &Path,
    then: impl FnOnce(&EditorTextView) + 'static,
) {
    reading::with_opened(cx, &workspace.as_workspace(), path, then);
}

/// Shows the bar that resolves the git conflicts of the editor `view` place by place, once the versions git
/// keeps are read; nothing outside a trusted workspace, in a remote one, or for a file without conflicts.
pub fn resolve_git_conflicts(view: &EditorTextView) {
    conflict::start_git(view);
}

/// Opens the text a crash left unsaved in a new editor tab of `workspace`, marked unsaved; its copy stays until the
/// text is saved or given up. A look at its file follows with [`check_recovered`].
pub fn open_recovered(
    cx: &State,
    workspace: &(impl AsWorkspace + ?Sized),
    recovered: ide_document::recovery::Recovered,
    font_size: f64,
) -> Retained<EditorTextView> {
    opening::open_recovered(cx, &workspace.as_workspace(), recovered, font_size)
}

/// The copies of unsaved text a crash left behind, which [`bring_back`] opens; none without a place for them.
pub fn pending_copies(cx: &State) -> Vec<ide_document::recovery::Pending> {
    let Some(copies) = recovery::place(cx) else {
        return Vec::new();
    };
    copies.pending().unwrap_or_else(|error| {
        ide_core::diag::report("recovery copies", error);
        Vec::new()
    })
}

/// Opens the copy `id` a crash left behind in a new editor tab of `workspace`, marked unsaved, then looks at its file:
/// one unchanged since keeps the text as it came back, one changed meanwhile gets the bar above the editor.
pub fn bring_back(
    cx: &State,
    workspace: &(impl AsWorkspace + ?Sized),
    id: &RecoveryId,
) -> Option<Retained<EditorTextView>> {
    let recovered = recovery::place(cx)?
        .restore(id)
        .map_err(|error| ide_core::diag::report("recovery copy", error))
        .ok()?;
    let view = open_recovered(cx, workspace, recovered, host::settings().font_size);
    on_disk::look(cx, &view, crate::held::shared::Look::Recovered);
    Some(view)
}

/// Fills `host`, the view of a tab the app restored, with an editor of `document`, whose copy against a crash is
/// `recovery`.
pub fn attach_restored(
    cx: &State,
    workspace: &(impl AsWorkspace + ?Sized),
    tab: TabId,
    host: &objc2_app_kit::NSView,
    document: ide_document::Document,
    font_size: f64,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    opening::attach_restored(cx, &workspace.as_workspace(), tab, host, document, font_size, recovery)
}

/// Shows `beside`, such as a Markdown preview, to the right of the text of `view`, or with `None` takes it away, where
/// every editor has room for it; the format bar's preview button follows [`PreviewsHost::preview_shown`].
pub fn set_beside(view: &EditorTextView, beside: Option<&objc2_app_kit::NSView>) {
    container::set_beside(view, beside);
    markdown::refresh_bar(view);
}

/// The editor in tab `id` of `workspace` is about to close.
pub fn closing(cx: &State, workspace: &(impl AsWorkspace + ?Sized), id: TabId) {
    if let Some(view) = editor_of_tab(cx, workspace, id) {
        crate::closing::gone(&view);
    }
}

/// The file and the copy against a crash of the editor in tab `id` of `workspace`, if that tab is an editor.
pub fn tab_document(
    cx: &State,
    workspace: &(impl AsWorkspace + ?Sized),
    id: TabId,
) -> Option<(Option<PathBuf>, RecoveryId)> {
    let view = editor_of_tab(cx, workspace, id)?;
    let path = view.document().path().map(Path::to_path_buf);
    Some((path, view.ivars().file.recovery.clone()))
}

/// Whether the editor in tab `id` of `workspace` may close: saved, or the user said so; `Later` when the user asked
/// to save or the editor saves on its own, and `again` hears once the write is over. `Yes` for a tab that is no editor.
pub fn may_close(cx: &State, workspace: &(impl AsWorkspace + ?Sized), id: TabId, again: &Again) -> Answer {
    crate::closing::may_close(cx, &workspace.as_workspace(), id, again)
}

/// Whether no editor of `workspaces` writes its text on its own, to be known before the user is asked about giving
/// unsaved text up, which must not reach the disk afterwards; else `again` hears once those writes are over.
pub fn settled(cx: &State, workspaces: &[impl AsWorkspace], again: &Again) -> bool {
    let views: Vec<_> = (workspaces.iter())
        .flat_map(|workspace| crate::view::editors_in(cx, workspace))
        .collect();
    crate::closing::settled(&views, again)
}

/// The names of the documents in `workspace` whose text closing would lose: unsaved changes, and files gone from disk.
pub fn unsaved_in(cx: &State, workspace: &(impl AsWorkspace + ?Sized)) -> Vec<String> {
    crate::closing::unsaved_in(cx, &workspace.as_workspace())
}

/// Gives up the changes in the editors of `workspace` and their crash copies, as "Nicht sichern" does.
pub fn discard_changes(cx: &State, workspace: &(impl AsWorkspace + ?Sized)) {
    crate::closing::discard_changes(cx, &workspace.as_workspace());
}

/// Writes the copy of every editor of `workspace` that holds unsaved text, as after a close the user cancelled.
pub fn store_copies(cx: &State, workspace: &(impl AsWorkspace + ?Sized)) {
    crate::closing::store_copies(cx, &workspace.as_workspace());
}

/// Whether an open editor has unsaved changes, as "Alles sichern" is enabled then.
pub fn has_unsaved(cx: &State) -> bool {
    !crate::closing::unsaved(cx).is_empty()
}

/// At a quit the user agreed to: drops the copies of every open editor; what to wait for before the app ends.
pub fn quit(cx: &State) -> QuitCopies {
    recovery::quit(cx)
}

/// Where the caret of an editor is and what is around it, as a task's variables need it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Caret {
    /// The file shown, if it has one.
    pub path: Option<PathBuf>,
    /// The caret's line, from 1.
    pub line: u32,
    /// The caret's column in characters, from 1.
    pub column: u32,
    /// The text selected, if any is.
    pub selection: Option<String>,
    /// The innermost symbol the caret is in, by the parse of the file.
    pub symbol: Option<String>,
}

/// Where the caret of `view` is, at the start of its selection.
pub fn caret(view: &EditorTextView) -> Caret {
    let range = view.selectedRange();
    let document = view.document();
    let text = document.text();
    let start = text.utf16_to_byte(range.location.min(text.len_utf16())).unwrap_or(0);
    let end = text
        .utf16_to_byte((range.location + range.length).min(text.len_utf16()))
        .unwrap_or(start);
    let point = text.point(start).unwrap_or_default();
    let number = |n: usize| u32::try_from(n + 1).unwrap_or(u32::MAX);
    #[cfg(feature = "syntax")]
    let symbol = crate::structure::symbol_at(view, start);
    #[cfg(not(feature = "syntax"))]
    let symbol = None;
    let selection = (end > start).then(|| text.rope().byte_slice(start..end).to_string());
    Caret {
        path: document.path().map(Path::to_path_buf),
        line: number(point.line),
        column: number(point.utf32),
        selection,
        symbol,
    }
}

/// Looks at the files of open editors in `dirs` and takes what changed on disk, as the folder's watcher reports it.
pub fn files_changed(cx: &State, dirs: &[PathBuf]) {
    look_where(cx, |path| {
        path.parent().is_some_and(|parent| dirs.iter().any(|dir| dir == parent))
    });
}

/// Looks at the files of every open editor below `root` and takes what changed on disk, after a git operation of the
/// app's own: the watcher reports only folders the file tree has read.
pub fn check_disk_below(cx: &State, root: &Path) {
    look_where(cx, |path| path.starts_with(root));
}

/// Every open editor takes what changed on disk, as when the app comes to the front again and no watcher saw it.
pub fn check_disk(cx: &State) {
    look_where(cx, |_| true);
}

fn look_where(cx: &State, wanted: impl Fn(&Path) -> bool) {
    for view in cx.editors().live() {
        let wanted = view.document().path().is_some_and(&wanted);
        if wanted {
            on_disk::look(cx, &view, crate::held::shared::Look::Changed);
        }
    }
}

/// Looks at the file of each editor whose text came back after a crash, `ids` naming their copies: a file unchanged
/// since, or holding the same text, leaves the text as it came back; a file changed meanwhile gets the bar, never
/// merged without a word.
pub fn check_recovered(cx: &State, ids: &[RecoveryId]) {
    for view in cx.editors().live() {
        if ids.contains(&view.ivars().file.recovery) {
            on_disk::look(cx, &view, crate::held::shared::Look::Recovered);
        }
    }
}
