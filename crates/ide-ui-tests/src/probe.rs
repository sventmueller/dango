//! What the self-test reads from and does with a window's Tests panel: its rows and coverage as plain data, and the
//! actions of its buttons, carried out through the code they run.

use std::path::Path;

use ide_test::{Scope, State, Tool};
use ide_ui_common::workspace_host::AsWorkspace;
use objc2::rc::Retained;

use crate::flow::Event;
use crate::panel::TestsPanel;

fn panel(window: &(impl AsWorkspace + ?Sized)) -> Option<Retained<TestsPanel>> {
    crate::host::of(&crate::host::host().state(), window.as_workspace())
}

/// Whether the window has a Tests panel.
pub fn exists(window: &(impl AsWorkspace + ?Sized)) -> bool {
    panel(window).is_some()
}

/// The panel's rows as their indentation, label and state.
pub fn rows(window: &(impl AsWorkspace + ?Sized)) -> Vec<(usize, String, State)> {
    panel(window).map(|p| p.shown()).unwrap_or_default()
}

/// Whether the panel shows its tree rather than the hint that no test ran yet.
pub fn tree_shown(window: &(impl AsWorkspace + ?Sized)) -> bool {
    panel(window).is_some_and(|p| p.tree_shown())
}

/// The test tools the panel found in the folder.
pub fn tools_found(window: &(impl AsWorkspace + ?Sized)) -> Vec<Tool> {
    panel(window).map(|p| p.tools_found()).unwrap_or_default()
}

/// The failed asserts the panel marks in `path`, by line and message.
pub fn failures_in(window: &(impl AsWorkspace + ?Sized), path: &Path) -> Vec<(u32, String)> {
    panel(window).map(|p| p.failures_in(path)).unwrap_or_default()
}

/// Whether a run goes on or is about to start.
pub fn running(window: &(impl AsWorkspace + ?Sized)) -> bool {
    panel(window).is_some_and(|p| p.running())
}

/// The rows of the coverage list, each file and its share, while the list shows.
pub fn coverage_rows(window: &(impl AsWorkspace + ?Sized)) -> Option<Vec<(String, String)>> {
    panel(window)?.coverage_rows()
}

/// Lists the folder's tests, of every tool with `all`, as the panel does once it shows.
pub fn list(window: &(impl AsWorkspace + ?Sized), all: bool) {
    if let Some(panel) = panel(window) {
        panel.tell(Event::List { all });
    }
}

/// Runs the tests of `tool` in `scope`, as the panel's commands do.
pub fn run(window: &(impl AsWorkspace + ?Sized), tool: Tool, scope: Scope) {
    if let Some(panel) = panel(window) {
        panel.tell(Event::Run(tool, scope));
    }
}

/// Runs every test with coverage and shows what it finds, as the header's two buttons do.
pub fn run_all_with_coverage(window: &(impl AsWorkspace + ?Sized)) {
    if let Some(panel) = panel(window) {
        panel.run_all_with_coverage();
    }
}

/// Takes `lcov`, an lcov tracefile with paths below the panel's folder, as the report of a run with coverage of
/// `cargo test` that began now; whether the window has a panel to take it.
pub fn take_coverage_report(window: &(impl AsWorkspace + ?Sized), lcov: &str) -> bool {
    panel(window).map(|p| p.take_coverage_report(lcov)).is_some()
}
