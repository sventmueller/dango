//! The Tests panel (B27, E110, E111) as the app reaches it: `ide_ui_tests` by the window, with the app context's
//! state handed along (E143), and the app as the panel's host.

use std::path::Path;
use std::rc::Rc;

use ide_test::State;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSMenuItem};

use crate::context::AppContext;
use crate::editor::{EditorTextView, EditorWindow};
use crate::window::WindowController;

impl ide_ui_tests::TrustHost for crate::host::AppHost {
    fn is_trusted(&self, root: &Path) -> bool {
        crate::project::is_trusted(root)
    }
}

impl ide_ui_tests::Host for crate::host::AppHost {
    fn state(&self) -> Rc<ide_ui_tests::State> {
        self.context().tests().clone()
    }
}

/// The window shows a folder: its panel lists the tests once it shows or an editor's gutter needs them.
pub(crate) fn attach(controller: &WindowController) {
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    let remote = crate::window::remote_of(controller);
    ide_ui_tests::attach(controller.context().tests(), controller.handle(), root, remote);
}

/// The user trusts `root` now: its panels list their tests, if they were needed already.
pub(crate) fn trust_changed(cx: &Rc<AppContext>, root: &Path) {
    ide_ui_tests::trust_changed(cx.tests(), root);
}

/// The window's folder closes: its panel goes.
pub(crate) fn window_closed(controller: &WindowController) {
    ide_ui_tests::window_closed(controller.context().tests(), controller.handle());
}

/// Runs the test at the caret, or says there is none (⌃⌥⌘U).
pub(crate) fn run_at_cursor(controller: &WindowController) {
    ide_ui_tests::run_at_cursor(controller.context().tests(), controller.handle());
}

pub(crate) fn debug_at_cursor(controller: &WindowController) {
    ide_ui_tests::debug_at_cursor(controller.context().tests(), controller.handle());
}

/// Runs the last test run again (⌃⌥⌘G).
pub(crate) fn rerun(controller: &WindowController) {
    ide_ui_tests::rerun(controller.context().tests(), controller.handle());
}

pub(crate) fn run_all(controller: &WindowController) {
    ide_ui_tests::run_all(controller.context().tests(), controller.handle());
}

/// The state of the test whose source starts at `line` of `editor`, from 0, for the gutter's symbol.
pub(crate) fn gutter_mark(editor: &EditorTextView, line: usize) -> Option<State> {
    let controller = editor.controller()?;
    ide_ui_tests::gutter_mark(controller.context().tests(), editor, line)
}

/// The lines of `editor` the last test run with coverage ran (E350).
pub(crate) fn coverage(editor: &EditorTextView) -> Option<Box<dyn ide_ui_editor::LineCoverage>> {
    let controller = editor.controller()?;
    ide_ui_tests::coverage_marks(controller.context().tests(), editor)
}

/// Whether the gutter of `editor` shows a test's symbol at any line.
pub(crate) fn has_marks(editor: &EditorTextView) -> bool {
    editor
        .controller()
        .is_some_and(|c| ide_ui_tests::has_marks(c.context().tests(), editor))
}

/// A click on the gutter's test symbol at `line` of `editor`, from 0: runs the test, or debugs it with ⌥; whether
/// there was one.
pub(crate) fn gutter_click(editor: &EditorTextView, line: usize, debugging: bool) -> bool {
    editor
        .controller()
        .is_some_and(|c| ide_ui_tests::gutter_click(c.context().tests(), editor, line, debugging))
}

/// The items of the gutter's context menu at a test's line: run and debug it.
pub(crate) fn gutter_items(editor: &EditorTextView, line: usize) -> Vec<Retained<NSMenuItem>> {
    editor
        .controller()
        .map(|c| ide_ui_tests::gutter_items(c.context().tests(), editor, line))
        .unwrap_or_default()
}

/// The symbol and its description for `state`.
pub(crate) fn state_symbol(state: State) -> (&'static str, &'static str, Retained<NSColor>) {
    ide_ui_tests::state_symbol(state)
}

/// The Debug menu with its Tests section (E111).
pub(crate) fn with_menu_items(
    mtm: MainThreadMarker,
    debug_menu: Retained<NSMenuItem>,
    key: &dyn Fn(&str) -> String,
) -> Retained<NSMenuItem> {
    ide_ui_tests::with_menu_items(mtm, debug_menu, key)
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
