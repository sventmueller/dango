//! The Tests panel (B27, E110, E111): the tests of a window's folder in a tree, run through the supervisor and read by
//! the adapters of `ide_test`; a symbol in the gutter at each test, a mark at each failed assert, and the commands in
//! the Debug menu's Tests section. The crate knows a window only as a workspace by its id and reaches the app through
//! its `Host` (E99).

mod gutter;
mod host;
mod model;
mod outline;
mod panel;
mod run;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_test::{DebugTarget, Scope, TestId, Tool};
use ide_ui_common::workbench::{Panel, Panels, window_of};
use ide_ui_common::workspace_host::Workspace;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSMenuItem;
use splat_i18n::{t, tf};

pub use gutter::{gutter_click, gutter_items, gutter_mark};
pub use host::{Host, State, TrustHost, install};
pub use panel::{TestsPanel, state_symbol};

/// The source of the marks failed asserts leave, beside the language servers' own (E111).
pub const SOURCE: u64 = u64::MAX;

/// Runs `f` with the panel `id`, if its window is still open.
pub(crate) fn with_panel(id: u64, f: impl FnOnce(&TestsPanel)) {
    host::host().state().panels.with(id, f);
}

fn of(state: &State, window: Workspace) -> Option<Retained<TestsPanel>> {
    state.panels.of(window)
}

/// The window shows the folder `root`, the copy of `remote` for a remote workspace: its panel lists the tests, those
/// of tools that list by building from the sources, once it shows or an editor's gutter needs them.
pub fn attach(state: &State, window: Workspace, root: PathBuf, remote: Option<Rc<ide_ui_remote::Remote>>) {
    window_closed(state, window);
    let id = state.panels.next_id();
    let panel = TestsPanel::new(window.mtm(), id, window_of(window.id()), root, remote);
    let (page, header) = panel.build();
    window.set_panel_page(Panel::Tests, &page);
    window.set_panel_accessory(Panel::Tests, &header);
    state.panels.insert(id, panel);
    ide_ui_common::panel::watch_view(&page, move || with_panel(id, TestsPanel::needed), None);
}

/// The user trusts `root` now: its panels list their tests, if they were needed already.
pub fn trust_changed(state: &State, root: &Path) {
    for panel in state.panels.for_root(root) {
        panel.trusted();
    }
}

/// The window's folder closes: its panel goes.
pub fn window_closed(state: &State, window: Workspace) {
    state.panels.detach(window);
}

/// The test at the caret of the focused editor of `window`, with its tool.
fn at_cursor(state: &State, window: Workspace) -> Option<(Retained<TestsPanel>, Tool, TestId)> {
    window.parts_ready();
    let panel = of(state, window)?;
    let editor = ide_ui_editor::focused_editor(&window)?;
    let path = editor.document().path()?.to_path_buf();
    let line = gutter::caret_line(&editor);
    panel.needed();
    gutter::locate(&panel, &editor);
    let found = panel
        .ivars()
        .board
        .borrow()
        .at(&path, line)
        .map(|e| (e.tool, e.test.id.clone()));
    let (tool, id) = found?;
    Some((panel, tool, id))
}

/// Runs the test at the caret, or says there is none (⌃⌥⌘U).
pub fn run_at_cursor(state: &State, window: Workspace) {
    match at_cursor(state, window) {
        Some((panel, tool, id)) => panel.run(tool, Scope::Test(id)),
        None => ide_ui_common::alert::warn(window.mtm(), t("Kein Test an der Einfügemarke"), ""),
    }
}

/// Debugs the test at the caret.
pub fn debug_at_cursor(state: &State, window: Workspace) {
    match at_cursor(state, window) {
        Some((panel, tool, id)) => debug(&panel, tool, &id),
        None => ide_ui_common::alert::warn(window.mtm(), t("Kein Test an der Einfügemarke"), ""),
    }
}

/// Runs the last test run again (⌃⌥⌘G).
pub fn rerun(state: &State, window: Workspace) {
    window.parts_ready();
    if let Some(panel) = of(state, window) {
        panel.rerun();
    }
}

/// Runs every test of the folder.
pub fn run_all(state: &State, window: Workspace) {
    window.parts_ready();
    if let Some(panel) = of(state, window) {
        window.activate_panel(Panel::Tests);
        panel.run_everything();
    }
}

/// Debugs the test `id` of `tool` in the panel's window, as the Debug panel does a program (C31, F27).
pub(crate) fn debug(panel: &TestsPanel, tool: Tool, id: &TestId) {
    let Some(target) = tool.debug(&panel.folder(tool), id) else {
        let text = tf("Tests von {} lassen sich nicht debuggen", &[tool.name()]);
        ide_ui_common::alert::warn(panel.mtm(), &text, "");
        return;
    };
    let program = match target {
        DebugTarget::Native { build, args } => {
            let target = id.package.clone();
            ide_dap::TestProgram::Native {
                build: build.args,
                cwd: build.cwd,
                target,
                args,
            }
        }
        DebugTarget::Go { package, args } => ide_dap::TestProgram::Go { package, args },
        DebugTarget::PythonModule { module, args, cwd } => ide_dap::TestProgram::PythonModule { module, args, cwd },
        DebugTarget::Node { program, args, cwd } => ide_dap::TestProgram::Node { program, args, cwd },
    };
    let name = id.name.rsplit("::").next().unwrap_or(&id.name).to_string();
    let workspace = Workspace::new(ide_ui_common::workbench::workspace_of(panel.window()));
    ide_ui_debug::debug_test(workspace, name, program);
}

/// The Debug menu with its Tests section (E111): run and debug the test at the caret, run the last run again and every
/// test; the shortcuts are Xcode's, ⌘U stays Underline (HIG).
pub fn with_menu_items(
    mtm: MainThreadMarker,
    debug_menu: Retained<NSMenuItem>,
    key: &dyn Fn(&str) -> String,
) -> Retained<NSMenuItem> {
    let Some(menu) = debug_menu.submenu() else {
        return debug_menu;
    };
    menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(mtm));
    for (title, action, command) in [
        (
            t("Test an der Einfügemarke ausführen"),
            objc2::sel!(ideTestRunAtCursor:),
            "test.runAtCursor",
        ),
        (
            t("Test an der Einfügemarke debuggen"),
            objc2::sel!(ideTestDebugAtCursor:),
            "",
        ),
        (
            t("Letzten Testlauf wiederholen"),
            objc2::sel!(ideTestRerun:),
            "test.rerun",
        ),
        (t("Alle Tests ausführen"), objc2::sel!(ideTestRunAll:), ""),
    ] {
        let shortcut = if command.is_empty() {
            String::new()
        } else {
            key(command)
        };
        menu.addItem(&ide_ui_common::util::item(mtm, title, Some(action), &shortcut));
    }
    debug_menu
}

#[cfg(test)]
mod testing;

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
