//! The tests in an editor's gutter: a symbol at each test with its state, a click that runs or debugs it, and the
//! marks of failed asserts; the tests of a file are found in its text, read once per revision. Beside them the lines the
//! last run with coverage ran (E350), grey once the file changed since the run, and nothing while the user hides them.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_test::coverage::Lines;
use ide_test::{Scope, State};
use ide_ui_common::workbench::Panels;
use ide_ui_common::workspace_host::Workspace;
use ide_ui_editor::EditorTextView;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSMenuItem;
use splat_i18n::t;

use crate::flow::Event;
use crate::host::{of, with_panel};
use crate::panel::TestsPanel;

/// The source of the marks failed asserts leave, beside the language servers' own (E111).
pub const SOURCE: u64 = u64::MAX;

/// The line of the caret of `editor`, from 1.
pub(crate) fn caret_line(editor: &EditorTextView) -> u32 {
    let at = editor.selectedRange().location;
    let document = editor.document();
    let text = document.text();
    let byte = text.utf16_to_byte(at.min(text.len_utf16())).unwrap_or(0);
    u32::try_from(text.line_of(byte) + 1).unwrap_or(u32::MAX)
}

/// Gives the panel's tests the lines `editor`'s text shows them on, the text read once per revision of it.
pub(crate) fn locate(panel: &TestsPanel, editor: &EditorTextView) {
    let Some((path, document)) = editor
        .document()
        .path()
        .map(|path| (path.to_path_buf(), editor.document().revision()))
    else {
        return;
    };
    let found = {
        let mut marks = panel.ivars().marks.borrow_mut();
        let marks = marks.entry(path.clone()).or_default();
        if marks.read != Some(document) {
            let text = editor.document().text().to_string();
            marks.found = ide_test::board::in_source(&path, &text);
            marks.read = Some(document);
        }
        marks.found.clone()
    };
    place(panel, &path, &found);
}

/// As [`locate`], with the text read on a lane once per revision; the editors of the file draw their gutter again
/// when it placed tests.
fn locate_soon(panel: &TestsPanel, editor: &EditorTextView) {
    let (path, revision, text) = {
        let document = editor.document();
        let Some(path) = document.path() else { return };
        (path.to_path_buf(), document.revision(), document.text().clone())
    };
    let found = {
        let mut marks = panel.ivars().marks.borrow_mut();
        let marks = marks.entry(path.clone()).or_default();
        if marks.read == Some(revision) {
            Some(marks.found.clone())
        } else if marks.reading == Some(revision) {
            return;
        } else {
            marks.reading = Some(revision);
            None
        }
    };
    if let Some(found) = found {
        place(panel, &path, &found);
        return;
    }
    let id = panel.id();
    let shown_in = dispatch2::MainThreadBound::new(objc2::rc::Weak::from(editor), editor.mtm());
    let asked = path.clone();
    let read = move || {
        let found = ide_test::board::in_source(&asked, &text.to_string());
        (asked, found)
    };
    let answer = move |answer: Option<(PathBuf, Vec<(String, u32)>)>| {
        ide_ui_common::util::main_soon(move || {
            if let Some((path, found)) = answer {
                let editor = objc2::MainThreadMarker::new().and_then(|mtm| shown_in.get(mtm).load());
                with_panel(id, |panel| located(panel, &path, revision, &found, editor.as_deref()));
            }
        });
    };
    if ide_core::lane::WORK.ask(read, answer).is_err() {
        if let Some(marks) = panel.ivars().marks.borrow_mut().get_mut(&path) {
            marks.reading = None;
        }
        ide_ui_common::diag::report("finding the tests in a file", "the work lane took no more work");
    }
}

/// The lane read the tests of `path` at `revision`, asked by `editor`: the panel keeps them, unless it read a later
/// text since, and the editor shows the tests it placed.
fn located(
    panel: &TestsPanel,
    path: &Path,
    revision: ide_document::Revision,
    found: &[(String, u32)],
    editor: Option<&EditorTextView>,
) {
    let taken = panel
        .ivars()
        .marks
        .borrow_mut()
        .entry(path.to_path_buf())
        .or_default()
        .take(revision, found);
    if !taken {
        return;
    }
    if !found.is_empty() {
        panel.tell(Event::Needed);
    }
    if place(panel, path, found)
        && let Some(editor) = editor
    {
        ide_ui_editor::redraw_gutter(editor);
    }
}

/// Puts the tests `found` in `path` on the panel's board, and shows the panel if it knew none there; whether any
/// test got its place.
fn place(panel: &TestsPanel, path: &Path, found: &[(String, u32)]) -> bool {
    if found.is_empty() {
        return false;
    }
    let known = !panel.board().tests_in(path).is_empty();
    let before = panel.board().revision();
    panel.board_mut().place(path, found);
    if !known {
        panel.show();
    }
    panel.board().revision() != before
}

/// The panel's tests or failures changed: the editors of its folder show their marks again.
pub(crate) fn marks_changed(panel: &TestsPanel) {
    for editor in ide_ui_editor::all_editors() {
        let Some(path) = editor.document().path().map(Path::to_path_buf) else {
            continue;
        };
        if !path.starts_with(panel.root()) {
            continue;
        }
        let failures = panel.board().failures_in(&path);
        ide_ui_lsp::show_failures(&*editor, SOURCE, &failures);
        ide_ui_editor::redraw_gutter(&editor);
    }
}

/// The panel of the window `editor` is in.
fn panel_of(state: &crate::host::State, editor: &EditorTextView) -> Option<Retained<TestsPanel>> {
    of(state, Workspace::open(editor.workspace_id())?)
}

/// The state of the test whose source starts at `line` of `editor`, from 0, for the gutter's symbol.
pub fn gutter_mark(state: &crate::host::State, editor: &EditorTextView, line: usize) -> Option<State> {
    let panel = panel_of(state, editor)?;
    let (path, document) = {
        let document = editor.document();
        (document.path()?.to_path_buf(), document.revision())
    };
    let board = panel.board().revision();
    let fresh = panel
        .ivars()
        .marks
        .borrow()
        .get(&path)
        .is_some_and(|m| m.fresh(board, document));
    if !fresh {
        if ide_test::named_as_test(&path) {
            panel.tell(Event::Needed);
        }
        if panel.board().tests_in(&path).is_empty() {
            locate_soon(&panel, editor);
        }
        let board = panel.board();
        let mut marks = panel.ivars().marks.borrow_mut();
        marks.entry(path.clone()).or_default().show(&board, &path, document);
    }
    let line = u32::try_from(line + 1).ok()?;
    let marks = panel.ivars().marks.borrow();
    marks.get(&path)?.by_line.get(&line).copied()
}

/// Whether the gutter of `editor` shows a test's symbol at any line, as far as it drew it; it lists no tests for it.
pub fn has_marks(state: &crate::host::State, editor: &EditorTextView) -> bool {
    let (Some(panel), Some(path)) = (panel_of(state, editor), editor.document().path().map(Path::to_path_buf)) else {
        return false;
    };
    panel
        .ivars()
        .marks
        .borrow()
        .get(&path)
        .is_some_and(|marks| !marks.by_line.is_empty())
}

/// A click on the gutter's test symbol at `line` of `editor`, from 0: runs the test, or debugs it with ⌥; whether
/// there was one.
pub fn gutter_click(state: &crate::host::State, editor: &EditorTextView, line: usize, debugging: bool) -> bool {
    let Some(window) = Workspace::open(editor.workspace_id()) else {
        return false;
    };
    window.parts_ready();
    let Some(panel) = of(state, window) else { return false };
    let Some(path) = editor.document().path().map(Path::to_path_buf) else {
        return false;
    };
    let line = u32::try_from(line + 1).unwrap_or(u32::MAX);
    let found = {
        let board = panel.board();
        board
            .tests_in(&path)
            .into_iter()
            .find(|(l, _)| *l == line)
            .map(|(_, e)| (e.tool, e.test.id.clone()))
    };
    let Some((tool, id)) = found else { return false };
    if debugging {
        panel.debug(tool, &id);
    } else {
        panel.tell(Event::Run(tool, Scope::Test(id)));
    }
    true
}

/// The items of the gutter's context menu at a test's line: run and debug it.
pub fn gutter_items(state: &crate::host::State, editor: &EditorTextView, line: usize) -> Vec<Retained<NSMenuItem>> {
    if gutter_mark(state, editor, line).is_none() {
        return Vec::new();
    }
    let mtm = editor.mtm();
    let item = ide_ui_common::util::item;
    let run = item(mtm, t("Test ausführen"), Some(objc2::sel!(ideTestRunAtLine:)), "");
    let debug = item(mtm, t("Test debuggen"), Some(objc2::sel!(ideTestDebugAtLine:)), "");
    let tag = isize::try_from(line).unwrap_or(-1);
    run.setTag(tag);
    debug.setTag(tag);
    vec![run, debug]
}

/// The lines of one editor's file, as the column draws them.
struct CoveredLines {
    lines: Rc<Lines>,
    stale: bool,
}

impl ide_ui_editor::LineCoverage for CoveredLines {
    fn at(&self, line: usize) -> Option<bool> {
        self.lines.at(u32::try_from(line + 1).ok()?)
    }

    fn stale(&self) -> bool {
        self.stale
    }
}

/// The lines the last run with coverage of the panel of `editor`'s window ran in its file, unless the user hid them.
pub fn coverage_marks(
    state: &crate::host::State,
    editor: &EditorTextView,
) -> Option<Box<dyn ide_ui_editor::LineCoverage>> {
    let panel = panel_of(state, editor)?;
    let (path, revision, dirty) = {
        let document = editor.document();
        (document.path()?.to_path_buf(), document.revision(), document.is_dirty())
    };
    let (lines, stale, turned) = {
        let shown = &mut panel.flow_mut().coverage;
        let written = shown.written(&path);
        shown.lines_of(&path, revision, dirty, || written)?
    };
    if turned {
        ide_ui_editor::redraw_gutter(editor);
    }
    Some(Box::new(CoveredLines { lines, stale }))
}

/// The panel's coverage changed or was hidden: the editors of its folder draw their column again.
pub(crate) fn coverage_changed(panel: &TestsPanel) {
    for editor in ide_ui_editor::all_editors() {
        let inside = editor
            .document()
            .path()
            .is_some_and(|path: &Path| path.starts_with(panel.root()));
        if inside {
            ide_ui_editor::redraw_gutter(&editor);
        }
    }
}
