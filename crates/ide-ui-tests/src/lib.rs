//! The Tests panel (B27, E110, E111): the tests of a window's folder in a tree, run through the supervisor and read by
//! the adapters of `ide_test`; a symbol in the gutter at each test, a mark at each failed assert, and the commands in
//! the Debug menu's Tests section. The crate knows a window only as a workspace by its id and reaches the app through
//! its `Host` (E99).

pub mod agent_tools;
mod agents;
mod coverage;
mod flow;
mod gutter;
mod host;
mod model;
mod outline;
mod panel;
mod run;
mod scratch;
mod there;
mod work;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_test::{Scope, TestId, Tool};
use ide_ui_common::panel::PanelFolder;
use ide_ui_common::workbench::{Panel, Panels, window_of};
use ide_ui_common::workspace_host::Workspace;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;
use splat_i18n::t;

use flow::Event;
use host::of;

pub use gutter::{SOURCE, coverage_marks, gutter_click, gutter_items, gutter_mark, has_marks};
pub use host::{Host, State, TrustHost, install};
pub use panel::{TestsPanel, state_symbol};

/// The window shows the folder `root`, the copy of `remote` for a remote workspace: its panel lists the tests, those
/// of tools that list by building from the sources, once it shows or an editor's gutter needs them. Its tests are
/// debugged by the window's panel among those of `debugger`.
pub fn attach(
    state: &State,
    debugger: &Rc<ide_ui_debug::State>,
    editor: &ide_ui_editor::State,
    window: Workspace,
    root: PathBuf,
    remote: Option<Rc<ide_ui_remote::Remote>>,
) {
    window_closed(state, window);
    let folder = PanelFolder {
        id: state.panels.next_id(),
        window: window_of(window.id()),
        root,
        remote,
    };
    let panel = TestsPanel::new(window.mtm(), &state.panels, debugger, editor, folder);
    let (page, header) = panel.build();
    window.set_panel_page(Panel::Tests, &page);
    window.set_panel_accessory(Panel::Tests, &header);
    let handle = panel.handle();
    state.panels.insert(handle.id(), panel);
    ide_ui_common::panel::watch_view(&page, move || handle.with(|panel| panel.tell(Event::Needed)), None);
}

/// The user trusts `root` now: its panels list their tests, if they were needed already.
pub fn trust_changed(state: &State, root: &Path) {
    for panel in state.panels.for_root(root) {
        panel.tell(Event::Trusted);
    }
}

/// The window's folder closes: its panel goes.
pub fn window_closed(state: &State, window: Workspace) {
    if let Some(panel) = of(state, window) {
        panel.tell(Event::Closed);
    }
    state.panels.detach(window);
}

/// The test at the caret of the focused editor of `window`, with its tool.
fn at_cursor(state: &State, window: Workspace) -> Option<(Retained<TestsPanel>, Tool, TestId)> {
    window.parts_ready();
    let panel = of(state, window)?;
    let editor = ide_ui_editor::focused_editor(panel.editor(), &window)?;
    let path = editor.document().path()?.to_path_buf();
    let line = gutter::caret_line(&editor);
    panel.tell(Event::Needed);
    gutter::locate(&panel, &editor);
    let found = panel.board().at(&path, line).map(|e| (e.tool, e.test.id.clone()));
    let (tool, id) = found?;
    Some((panel, tool, id))
}

/// Runs the test at the caret, or says there is none (⌃⌥⌘U).
pub fn run_at_cursor(state: &State, window: Workspace) {
    match at_cursor(state, window) {
        Some((panel, tool, id)) => panel.tell(Event::Run(tool, Scope::Test(id))),
        None => ide_ui_common::alert::warn(window.mtm(), t("Kein Test an der Einfügemarke"), ""),
    }
}

pub fn debug_at_cursor(state: &State, window: Workspace) {
    match at_cursor(state, window) {
        Some((panel, tool, id)) => panel.debug(tool, &id),
        None => ide_ui_common::alert::warn(window.mtm(), t("Kein Test an der Einfügemarke"), ""),
    }
}

/// Runs the last test run again (⌃⌥⌘G).
pub fn rerun(state: &State, window: Workspace) {
    window.parts_ready();
    if let Some(panel) = of(state, window) {
        panel.tell(Event::Rerun);
    }
}

pub fn run_all(state: &State, window: Workspace) {
    window.parts_ready();
    if let Some(panel) = of(state, window) {
        window.activate_panel(Panel::Tests);
        panel.tell(Event::RunAll);
    }
}

/// The Debug menu with its Tests section: run and debug the test at the caret, run the last run again and every test;
/// the shortcuts are Xcode's, ⌘U stays Underline (HIG).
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

#[cfg(feature = "selftest")]
pub mod probe;
