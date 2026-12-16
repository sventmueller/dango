//! The editor tab of a workspace: a TextKit 2 text view over one document of the model in `ide-document`, with syntax
//! colours, folds, further carets, Vim's keys (E105), change marks against the last commit, the bar about a file
//! changed on disk, and Markdown's format commands.
//!
//! The app installs a [`Host`], which holds the editors' [`State`]; the editor reaches the rest of its workspace through
//! `ide_ui_common::workspace_host`. Language servers, edit prediction, blame, the minimap, Sticky Scroll, exports and
//! dictation are features. Without `lsp` the crate starts no server and no formatter: the modules below `off` then
//! stand in for the parts left out, so that the rest of the editor calls them all the same.

#[cfg(feature = "blame")]
mod blame;
#[cfg(not(feature = "blame"))]
#[path = "off/blame.rs"]
mod blame;
#[cfg(feature = "blame")]
mod blame_column;
#[cfg(not(feature = "blame"))]
#[path = "off/blame_column.rs"]
mod blame_column;
mod changes;
mod closing;
mod compare;
mod conflict;
mod container;
mod context_menu;
mod editing;
mod encoding;
mod excerpt;
mod file;
mod fold;
mod highlight;
mod host;
mod indent;
#[cfg(feature = "lsp")]
mod inset_fragment;
#[cfg(feature = "lsp")]
pub mod insets;
#[cfg(not(feature = "lsp"))]
#[path = "off/insets.rs"]
mod insets;
#[cfg(feature = "lsp")]
mod lenses;
#[cfg(not(feature = "lsp"))]
#[path = "off/lenses.rs"]
mod lenses;
#[cfg(feature = "lsp")]
mod line_diagnostics;
#[cfg(not(feature = "lsp"))]
#[path = "off/line_diagnostics.rs"]
mod line_diagnostics;
mod local_history;
mod long_lines;
#[cfg(feature = "lsp")]
mod lsp;
#[cfg(not(feature = "lsp"))]
#[path = "off/lsp.rs"]
mod lsp;
#[cfg(feature = "lsp")]
mod lsp_editor;
pub mod markdown;
pub mod memory;
#[cfg(feature = "minimap")]
mod minimap;
#[cfg(not(feature = "minimap"))]
#[path = "off/minimap.rs"]
mod minimap;
mod multi;
mod on_disk;
mod opening;
mod output;
mod overlay;
mod permalink;
mod place;
#[cfg(feature = "prediction")]
pub mod predict;
#[cfg(not(feature = "prediction"))]
#[path = "off/predict.rs"]
mod predict;
mod reading;
mod recovery;
mod resync;
mod ruler;
mod saving;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod settings_change;
#[cfg(feature = "sticky")]
mod sticky;
#[cfg(not(feature = "sticky"))]
#[path = "off/sticky.rs"]
mod sticky;
#[cfg(feature = "syntax")]
mod structure;
#[cfg(not(feature = "syntax"))]
#[path = "off/structure.rs"]
mod structure;
mod style;
mod view;
mod viewport;
mod vim;
mod whitespace;

/// The helpers of `ide_ui_common::util`, with its constants of AppKit.
mod util {
    pub(crate) use ide_ui_common::constant;
    pub(crate) use ide_ui_common::util::*;
}

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_document::Change;
use ide_document::recovery::RecoveryId;
use ide_ui_common::registry::Registry;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{AsWorkspace, Files, TabId, Workspace, WorkspaceId};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker};
use objc2_foundation::{NSPoint, NSRect, NSSize};

#[cfg(feature = "blame")]
pub use blame::{at_line_end as blame_at_line_end, set_line_end as set_blame_at_line_end, with_view_items};
pub use closing::{Again, Answer, confirm_quit, save_below, save_every, unsaved_below};
pub use container::redraw_gutter;
pub use excerpt::{Excerpt, excerpt, excerpt_closed, excerpt_closing, on_excerpt_saved};
pub use fold::hidden_by_fold;
pub use host::{Host, LineCoverage, LineMarks, NoCopies, Settings, Style, TestMark, Then, Tools, install};
#[cfg(feature = "lsp")]
pub use lsp_editor::lsp_editor;
pub use markdown::{format_menu, open_in_splat_item, open_in_splat_menu_item, paste_plain_item, preview_item};
pub use output::show_text;
pub use overlay::follow as follow_overlay;
pub use place::{byte_y, byte_y_near, laid_out_line_rect, top_byte};
pub use recovery::QuitCopies;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
pub use settings_change::{FONT_MAX, FONT_MIN, apply as settings_changed, apply_all as all_settings_changed};
pub use settings_change::{holds as holds_keyboard, zoom};
pub use style::{code_font, palette_color};
pub use view::EditorTextView;

#[cfg(not(feature = "selftest"))]
pub(crate) use file::update_dirty;
use host::state;
#[cfg(feature = "lsp")]
pub(crate) use line_diagnostics::refresh as diagnostics_changed;
#[cfg(feature = "lsp")]
pub(crate) use minimap::redraw as redraw_minimap;
#[cfg(not(feature = "selftest"))]
pub(crate) use opening::toggle_wrap;
pub(crate) use saving::{save_soon, save_then};
pub(crate) use util::undo_step;

/// What the editors of an app share; the app holds it and gives it to the crate through [`Host::state`].
#[derive(Default)]
pub struct State {
    editors: Registry<Weak<EditorTextView>>,
    editor: EditorState,
    #[cfg(feature = "prediction")]
    predictions: predict::Predictions,
    /// Each workspace's editor tab that the next file opened as a preview replaces, with its key, where the app has no
    /// preview tabs of its own.
    pub(crate) previews: RefCell<HashMap<WorkspaceId, (TabId, String)>>,
}

impl State {
    /// The editors still open, in every workspace.
    pub fn editors(&self) -> &Registry<Weak<EditorTextView>> {
        &self.editors
    }

    /// The local history of the session (E347), which `make` gives the first time, for the app's [`Host::history`].
    pub fn local_history(
        &self,
        make: impl FnOnce() -> ide_document::history::History,
    ) -> ide_document::history::History {
        self.editor.local_history.get(make)
    }

    /// What the editors share beside the list of them.
    pub(crate) fn editor(&self) -> &EditorState {
        &self.editor
    }

    /// The providers of edit prediction and what the editors asked them.
    #[cfg(feature = "prediction")]
    pub fn predictions(&self) -> &predict::Predictions {
        &self.predictions
    }
}

/// The state of the editors beside the list of them.
#[derive(Default)]
pub(crate) struct EditorState {
    #[cfg(feature = "minimap")]
    minimap: minimap::Shown,
    #[cfg(feature = "sticky")]
    sticky: sticky::Lines,
    #[cfg(feature = "lsp")]
    line_diagnostics: line_diagnostics::Shown,
    vim: vim::Enabled,
    whitespace: whitespace::Shown,
    comparisons: compare::Comparisons,
    recovery_copies: recovery::RecoveryCopies,
    local_history: local_history::Shared,
    reads: reading::Reads,
    disk_found: on_disk::Found,
    #[cfg(all(feature = "selftest", feature = "lsp"))]
    forced_contrast: insets::ForcedContrast,
    /// The file the self-test has the next save panel offer.
    #[cfg(feature = "selftest")]
    offered: RefCell<Option<PathBuf>>,
}

/// The editors still open, in every workspace.
pub fn all_editors() -> Vec<Retained<EditorTextView>> {
    state().editors().live()
}

/// The open editor with `serial`, the number that other threads hold instead of the view.
pub fn find_editor(serial: EditorSerial) -> Option<Retained<EditorTextView>> {
    find_editor_in(&state(), serial)
}

/// The open editor of `cx` with `serial`, the number that other threads hold instead of the view.
pub fn find_editor_in(cx: &State, serial: EditorSerial) -> Option<Retained<EditorTextView>> {
    cx.editors().live().into_iter().find(|v| v.ivars().serial == serial)
}

pub fn editor_for(workspace: &(impl AsWorkspace + ?Sized), path: &Path) -> Option<Retained<EditorTextView>> {
    workspace_editors(&workspace.as_workspace())
        .into_iter()
        .find(|v| v.document().path() == Some(path) && !excerpt::is_excerpt(v))
}

/// The UTF-16 range of the lines on screen, with a margin.
pub(crate) fn visible_utf16(view: &EditorTextView) -> std::ops::Range<usize> {
    utf16_in(view, view.visibleRect())
}

/// The UTF-16 range of the lines laid out in `rect` of the view, with a margin of lines on both sides.
pub fn utf16_in(view: &EditorTextView, rect: NSRect) -> std::ops::Range<usize> {
    let lines = highlight::lines_in(view, rect);
    let length = view.document().text().len_utf16();
    let start = view.line_start(lines.start).unwrap_or(0);
    let end = view.line_start(lines.end).unwrap_or(length);
    start..end.max(start)
}

pub fn tab_of(view: &EditorTextView) -> Option<TabId> {
    view.ivars().tab.get()
}

/// The rectangle of line `line` across the whole width of `editor`.
pub fn line_rect(editor: &EditorTextView, line: usize) -> Option<NSRect> {
    let at = editor.line_start(line)?;
    let layout = editor.textLayoutManager()?;
    let content = editor.textContentStorage()?;
    let start = objc2_app_kit::NSTextElementProvider::documentRange(&*content).location();
    let location = content.locationFromLocation_withOffset(&start, isize::try_from(at).ok()?)?;
    let fragment = layout.textLayoutFragmentForLocation(&location)?;
    let frame = fragment.layoutFragmentFrame();
    let origin = editor.textContainerOrigin();
    Some(NSRect::new(
        NSPoint::new(0.0, frame.origin.y + origin.y),
        NSSize::new(editor.bounds().size.width, frame.size.height),
    ))
}

/// Takes the language server's folding ranges, as first line and last hidden line, or `None` for the indentation's.
#[cfg(feature = "lsp")]
pub(crate) fn set_server_folds(view: &EditorTextView, ranges: Option<Vec<(usize, usize)>>) {
    fold::set_server_ranges(view, ranges);
}

/// The file of `view` got a new name, as a server's rename of a file did: the tab follows.
#[cfg(feature = "lsp")]
pub(crate) fn path_changed(view: &EditorTextView) {
    use ide_ui_common::workspace_host::Tabs as _;
    if let (Some(path), Some(workspace), Some(tab)) = (
        view.document().path().map(Path::to_path_buf),
        view.workspace(),
        view.ivars().tab.get(),
    ) {
        workspace.set_tab_title(tab, &tab_title(&path));
    }
    lsp::opened(view);
    structure::schedule(view);
    changes::reload(view, true);
}

/// Something changed in a `.git` folder below `root`: the change marks of its editors follow the commit.
pub fn git_changed(root: &Path) {
    changes::git_changed(root);
}

/// The texts of the editors with unsaved changes to files below `root`, which a project search reads in place of
/// the files.
pub fn unsaved_buffers(root: &Path) -> Vec<(PathBuf, String)> {
    unsaved_texts(&state(), root)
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

/// Puts the unsaved texts a restored checkpoint held into their editors, opening in `workspace` the files not open,
/// each as one undoable step that leaves the editor unsaved.
pub fn take_back_buffers(workspace: &(impl AsWorkspace + ?Sized), buffers: Vec<(PathBuf, Vec<u8>)>) {
    let workspace = workspace.as_workspace();
    let cx = state();
    for (path, bytes) in buffers {
        let Ok(text) = String::from_utf8(bytes) else { continue };
        let apply = move |view: &EditorTextView| {
            reading::take_disk(view, move |view| {
                let changes = view.document_mut().replace_all(&text);
                match changes {
                    Ok(changes) => view.apply_model_changes(&changes),
                    Err(error) => ide_core::diag::report("taking back an unsaved text", error),
                }
                update_dirty(view);
            });
        };
        // A checkpoint names the file below its repository's root, which may differ from the editor's by a link, such
        // as `/var` for `/private/var`.
        let real = path.canonicalize().ok();
        let same = |held: &Path| {
            held == path
                || real
                    .as_deref()
                    .is_some_and(|real| held.canonicalize().is_ok_and(|h| h == real))
        };
        if let Some(view) = cx
            .editors()
            .live()
            .into_iter()
            .find(|v| v.document().path().is_some_and(same) && !excerpt::is_excerpt(v))
        {
            apply(&view);
        } else {
            workspace.open_file(&path);
            reading::with_opened(&workspace, &path, apply);
        }
    }
}

/// Adds the controls of the editor's own, such as Vim's mode, the indentation and dictation, to its status bar's
/// `stack`.
pub(crate) fn status_items(mtm: MainThreadMarker, view: &EditorTextView, stack: &objc2_app_kit::NSStackView) {
    vim::status_items(mtm, view, stack);
    indent::status_items(mtm, view, stack);
    predict::status_items(mtm, view, stack);
    #[cfg(feature = "dictation")]
    ide_ui_dictation::editor_items(mtm, std::rc::Rc::new(EditorField(view.ivars().workspace)), view, stack);
}

/// The editor of a workspace as a field that dictation goes into.
#[cfg(feature = "dictation")]
struct EditorField(WorkspaceId);

#[cfg(feature = "dictation")]
impl ide_ui_dictation::DictationField for EditorField {
    fn notice(&self, text: &str) -> bool {
        use ide_ui_common::workspace_host::Notices;
        Workspace::open(self.0)
            .inspect(|workspace| workspace.show_notice(text))
            .is_some()
    }
}

/// The tab size and whether `view` indents with spaces, for a language server's formatting, which keeps the final
/// newline where the file has one.
#[cfg(feature = "lsp")]
pub(crate) fn formatting_options(view: &EditorTextView) -> ide_lsp::lsp_types::FormattingOptions {
    let (tab_size, insert_spaces) = indent::formatting(view);
    let text = view.document();
    let len = text.text().rope().len_bytes();
    let final_newline = len > 0 && text.text().has_at(len - 1..len, "\n");
    formatting(tab_size, insert_spaces, final_newline)
}

/// Formatting options that ask to keep a `final_newline`, which servers such as the JSON one drop unless asked.
#[cfg(feature = "lsp")]
fn formatting(tab_size: u32, insert_spaces: bool, final_newline: bool) -> ide_lsp::lsp_types::FormattingOptions {
    ide_lsp::lsp_types::FormattingOptions {
        tab_size,
        insert_spaces,
        insert_final_newline: final_newline.then_some(true),
        ..Default::default()
    }
}

/// Opens `path` in an editor tab of `workspace`, or brings its open tab to the front; with `preview` in the
/// workspace's one preview tab, which the next preview replaces until the user edits or keeps it. A file that cannot
/// be read shows an alert.
pub fn open_tab(workspace: &(impl AsWorkspace + ?Sized), path: &Path, font_size: f64, preview: bool) {
    opening::open_tab(
        &state(),
        &workspace.as_workspace(),
        &document_path(path),
        font_size,
        preview,
    );
}

pub fn new_untitled(workspace: &(impl AsWorkspace + ?Sized), font_size: f64) {
    opening::new_untitled(&workspace.as_workspace(), font_size);
}

/// Opens `path` in `workspace`, or selects its tab, and puts the cursor on line `line` at column `column`, both
/// counted from 1 in characters as compilers print them; a column past the end means the line's end.
pub fn reveal_position(workspace: &(impl AsWorkspace + ?Sized), path: &Path, line: usize, column: usize) {
    opening::reveal_position(&workspace.as_workspace(), &document_path(path), line, column);
}

/// Opens `path` in `workspace`, or selects its tab, and marks `columns`, in UTF-16 code units, of line `line`,
/// counted from 1; `focus` selects them and gives the editor the keyboard focus.
pub fn reveal(
    workspace: &(impl AsWorkspace + ?Sized),
    path: &Path,
    line: u64,
    columns: std::ops::Range<usize>,
    focus: bool,
) {
    opening::reveal(&workspace.as_workspace(), &document_path(path), line, columns, focus);
}

/// Runs `then` with the editor of `path` in `workspace`: now, or once its tab opens after its read.
pub fn with_opened(workspace: &(impl AsWorkspace + ?Sized), path: &Path, then: impl FnOnce(&EditorTextView) + 'static) {
    reading::with_opened(&workspace.as_workspace(), path, then);
}

/// Shows the bar that resolves the git conflicts of the editor `view` place by place (E345), once the versions git
/// keeps are read; nothing outside a trusted workspace, in a remote one, or for a file without conflicts.
pub fn resolve_git_conflicts(view: &EditorTextView) {
    conflict::start_git(view);
}

/// Opens the text a crash left unsaved in a new editor tab of `workspace`, marked unsaved; its copy stays until the
/// text is saved or given up. A look at its file follows with [`check_recovered`].
pub fn open_recovered(
    workspace: &(impl AsWorkspace + ?Sized),
    recovered: ide_document::recovery::Recovered,
    font_size: f64,
) -> Retained<EditorTextView> {
    opening::open_recovered(&workspace.as_workspace(), recovered, font_size)
}

/// The copies of unsaved text a crash left behind, which [`bring_back`] opens; none without a place for them.
pub fn pending_copies() -> Vec<ide_document::recovery::Pending> {
    let Some(copies) = recovery::place(&state()) else {
        return Vec::new();
    };
    copies.pending().unwrap_or_else(|error| {
        ide_core::diag::report("recovery copies", error);
        Vec::new()
    })
}

/// Opens the copy `id` a crash left behind in a new editor tab of `workspace`, marked unsaved, then looks at its file:
/// one unchanged since keeps the text as it came back, one changed meanwhile gets the bar above the editor.
pub fn bring_back(workspace: &(impl AsWorkspace + ?Sized), id: &RecoveryId) -> Option<Retained<EditorTextView>> {
    let cx = state();
    let recovered = recovery::place(&cx)?
        .restore(id)
        .map_err(|error| ide_core::diag::report("recovery copy", error))
        .ok()?;
    let view = open_recovered(workspace, recovered, host::settings().font_size);
    on_disk::look(&cx, &view, on_disk::Look::Recovered);
    Some(view)
}

/// Fills `host`, the view of a tab the app restored, with an editor of `document`, whose copy against a crash is
/// `recovery`.
pub fn attach_restored(
    workspace: &(impl AsWorkspace + ?Sized),
    tab: TabId,
    host: &objc2_app_kit::NSView,
    document: ide_document::Document,
    font_size: f64,
    recovery: RecoveryId,
) -> Retained<EditorTextView> {
    opening::attach_restored(&workspace.as_workspace(), tab, host, document, font_size, recovery)
}

/// Shows `beside`, such as a Markdown preview, to the right of the text of `view`, or with `None` takes it away, where
/// every editor has room for it; the format bar's preview button follows [`Host::preview_shown`].
pub fn set_beside(view: &EditorTextView, beside: Option<&objc2_app_kit::NSView>) {
    container::set_beside(view, beside);
    markdown::refresh_bar(view);
}

/// The editor in tab `id` of `workspace` is about to close.
pub fn closing(workspace: &(impl AsWorkspace + ?Sized), id: TabId) {
    let cx = state();
    if let Some(view) = tab_editor(&cx, &workspace.as_workspace(), id) {
        let view: &EditorTextView = &view;
        multi::end_typing(view);
        saving::closed(view);
        lsp::closed(view);
        memory::closed(view);
        host::host().closing(view.serial());
        cx.editors()
            .retain(|w| w.load().is_some_and(|v| !std::ptr::eq(&*v, view)));
    }
}

/// The file and the copy against a crash of the editor in tab `id` of `workspace`, if that tab is an editor.
pub fn tab_document(workspace: &(impl AsWorkspace + ?Sized), id: TabId) -> Option<(Option<PathBuf>, RecoveryId)> {
    let view = editor_of_tab(workspace, id)?;
    let path = view.document().path().map(Path::to_path_buf);
    Some((path, view.ivars().file.recovery.clone()))
}

/// Whether the editor in tab `id` of `workspace` may close: saved, or the user said so; `Later` when the user asked
/// to save, and `again` hears once the write is over. `Yes` for a tab that is no editor.
pub fn may_close(workspace: &(impl AsWorkspace + ?Sized), id: TabId, again: &Again) -> Answer {
    closing::may_close(&state(), &workspace.as_workspace(), id, again)
}

/// The names of the documents in `workspace` whose text closing would lose: unsaved changes, and files gone from disk
/// (E43).
pub fn unsaved_in(workspace: &(impl AsWorkspace + ?Sized)) -> Vec<String> {
    closing::unsaved_in(&state(), &workspace.as_workspace())
}

/// Gives up the changes in the editors of `workspace` and their crash copies, as "Nicht sichern" does.
pub fn discard_changes(workspace: &(impl AsWorkspace + ?Sized)) {
    closing::discard_changes(&state(), &workspace.as_workspace());
}

/// Writes the copy of every editor of `workspace` that holds unsaved text, as after a close the user cancelled.
pub fn store_copies(workspace: &(impl AsWorkspace + ?Sized)) {
    closing::store_copies(&state(), &workspace.as_workspace());
}

/// Every editor keeps its copy and is asked again next time, as after a quit the user cancelled.
pub fn keep_copies() {
    closing::keep_copies(&state());
}

/// Whether an open editor has unsaved changes, as "Alles sichern" is enabled then.
pub fn has_unsaved() -> bool {
    !closing::unsaved(&state()).is_empty()
}

/// At a quit the user agreed to: drops the copies of every open editor; what to wait for before the app ends.
pub fn quit() -> QuitCopies {
    recovery::quit(&state())
}

/// Where the caret of an editor is and what is around it, as a task's variables need it (E374).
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
    let selection = (end > start).then(|| text.rope().byte_slice(start..end).to_string());
    Caret {
        path: document.path().map(Path::to_path_buf),
        line: number(point.line),
        column: number(point.utf32),
        selection,
        symbol: structure::symbol_at(view, start),
    }
}

/// The editor of `workspace` that has the keyboard focus, else the one in view.
pub fn focused_editor(workspace: &(impl AsWorkspace + ?Sized)) -> Option<Retained<EditorTextView>> {
    let workspace = workspace.as_workspace();
    let mine = workspace_editors(&workspace);
    let responder = workspace.window().and_then(|w| w.firstResponder());
    mine.iter()
        .find(|e| {
            responder
                .as_ref()
                .is_some_and(|r| std::ptr::eq(Retained::as_ptr(r).cast::<u8>(), Retained::as_ptr(e).cast::<u8>()))
        })
        .or_else(|| mine.iter().find(|e| !e.isHiddenOrHasHiddenAncestor()))
        .cloned()
}

/// The name of `path` as a tab and an alert show it.
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

pub fn tab_title(path: &Path) -> String {
    host::host().tab_title(path)
}

/// The path an editor knows the file at `path` by.
fn document_path(path: &Path) -> PathBuf {
    if host::style().canonical_paths {
        path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

pub fn tab_key(path: &Path) -> String {
    document_path(path).to_string_lossy().into_owned()
}

/// What other parts of the app follow of an edit of `view`, an editor of `cx`: the language server, the debugger, a
/// preview and a project search that shows unsaved text.
fn notify_change(cx: &State, view: &EditorTextView, change: &Change) {
    lsp::changed(view, change);
    predict::changed(cx, view);
    host::tools().changed(view, change);
    host::edited(view);
}

/// Looks at the files of open editors in `dirs` and takes what changed on disk, as the folder's watcher reports it.
pub fn files_changed(dirs: &[PathBuf]) {
    look_where(|path| path.parent().is_some_and(|parent| dirs.iter().any(|dir| dir == parent)));
}

/// Looks at the files of every open editor below `root` and takes what changed on disk, after a git operation of the
/// app's own: the watcher reports only folders the file tree has read.
pub fn check_disk_below(root: &Path) {
    look_where(|path| path.starts_with(root));
}

/// Every open editor takes what changed on disk, as when the app comes to the front again and no watcher saw it.
pub fn check_disk() {
    look_where(|_| true);
}

fn look_where(wanted: impl Fn(&Path) -> bool) {
    let cx = state();
    for view in cx.editors().live() {
        let wanted = view.document().path().is_some_and(&wanted);
        if wanted {
            on_disk::look(&cx, &view, on_disk::Look::Changed);
        }
    }
}

/// Looks at the file of each editor whose text came back after a crash, `ids` naming their copies: a file unchanged
/// since, or holding the same text, leaves the text as it came back; a file changed meanwhile gets the bar, never
/// merged without a word.
pub fn check_recovered(ids: &[RecoveryId]) {
    let cx = state();
    for view in cx.editors().live() {
        if ids.contains(&view.ivars().file.recovery) {
            on_disk::look(&cx, &view, on_disk::Look::Recovered);
        }
    }
}

pub fn editor_of_tab(workspace: &(impl AsWorkspace + ?Sized), tab: TabId) -> Option<Retained<EditorTextView>> {
    tab_editor(&state(), &workspace.as_workspace(), tab)
}

fn tab_editor(cx: &State, workspace: &Workspace, tab: TabId) -> Option<Retained<EditorTextView>> {
    editors_in(cx, workspace)
        .into_iter()
        .find(|view| view.ivars().tab.get() == Some(tab))
}

fn workspace_editors(workspace: &Workspace) -> Vec<Retained<EditorTextView>> {
    editors_in(&state(), workspace)
}

fn editors_in(cx: &State, workspace: &Workspace) -> Vec<Retained<EditorTextView>> {
    cx.editors()
        .live()
        .into_iter()
        .filter(|view| view.ivars().workspace == workspace.id())
        .collect()
}

#[cfg(test)]
mod name_tests {
    use std::path::Path;

    #[test]
    fn a_file_is_named_by_its_last_part_and_a_root_by_its_whole_path() {
        assert_eq!(super::display_name(Path::new("/Users/me/src/main.rs")), "main.rs");
        assert_eq!(super::display_name(Path::new("Makefile")), "Makefile");
        assert_eq!(super::display_name(Path::new("/")), "/");
        assert_eq!(super::display_name(Path::new("/tmp/..")), "/tmp/..");
    }
}

#[cfg(all(test, feature = "lsp"))]
mod tests {
    #[test]
    fn formatting_keeps_a_final_newline_only_where_the_file_has_one() {
        assert_eq!(super::formatting(4, true, true).insert_final_newline, Some(true));
        assert_eq!(super::formatting(4, true, false).insert_final_newline, None);
    }
}
