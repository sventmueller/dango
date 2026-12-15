//! The `coverage` scenario (E350): a fixed lcov report, taken by the Tests panel as a run with coverage would hand it
//! over, so no tool that measures coverage is needed; the editor tints the numbers of the lines a test ran and of
//! those none did, with tooltips that say which, and the panel lists the file with its share.

use std::path::PathBuf;

use objc2::rc::Retained;
use splat_i18n::{t, tf};

use super::helpers::{self, wait_until};
use super::{check, finish, give_up, snapshot};
use crate::editor::{self, EditorTextView};
use crate::window::{Panel, WindowController};

const SCENARIO: &str = "coverage";
const PROJECT: &str = "coverage-project";
const FILE: &str = "src/lib.rs";
const SOURCE: &str = "pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n\npub fn unused() -> u32 {\n    7\n}\n";
/// Lines 1 to 3 ran, 5 and 6 did not; 4 and 7 are not counted.
const LCOV: &str = "TN:\nSF:src/lib.rs\nDA:1,3\nDA:2,3\nDA:3,3\nDA:5,0\nDA:6,0\nLF:5\nLH:3\nend_of_record\n";

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn project_window() -> Option<Retained<WindowController>> {
    helpers::window_of(&root())
}

fn editor_view() -> Option<Retained<EditorTextView>> {
    editor::editor_for(&*project_window()?, &root().join(FILE))
}

fn expected() -> Vec<Option<bool>> {
    let ran = [Some(true), Some(true), Some(true), None, Some(false), Some(false), None];
    let lines = editor_view().map_or(ran.len(), |v| v.document().text().line_count());
    (0..lines).map(|line| ran.get(line).copied().flatten()).collect()
}

/// How many of the column's tooltips say a test ran the line, and how many say none did.
fn tips(view: &EditorTextView) -> (usize, usize) {
    let tips = editor::gutter_tips(view);
    let count = |said: &str| tips.iter().filter(|(_, tip)| tip == said).count();
    (count(t("Von Tests ausgeführt")), count(t("Von keinem Test ausgeführt")))
}

pub(crate) fn run() {
    helpers::open_project(SCENARIO, PROJECT, &[(FILE, SOURCE)], |controller| {
        controller.sidebar().activate_panel(Panel::Tests);
        helpers::wait_for_editor(&root(), &root().join(FILE), |view| {
            if view.is_none() {
                return give_up(SCENARIO, "the file opens in an editor");
            }
            wait_until(
                || {
                    project_window()
                        .and_then(|c| crate::tests_panel::panel_of(&c))
                        .is_some()
                },
                fed,
            );
        });
    });
}

fn fed(shown: bool) {
    let Some(panel) = project_window().and_then(|c| crate::tests_panel::panel_of(&c)) else {
        return give_up(SCENARIO, "the Tests panel shows");
    };
    check("the Tests panel shows", shown, "");
    panel.take_coverage_report(LCOV);
    wait_until(
        || {
            editor_view().is_some_and(|v| {
                if let Some(window) = v.window() {
                    window.displayIfNeeded();
                }
                tips(&v) == (3, 2)
            })
        },
        marked,
    );
}

fn marked(drawn: bool) {
    let Some(view) = editor_view() else {
        return give_up(SCENARIO, "the file's editor is open");
    };
    let lines = editor::coverage_lines(&view);
    check(
        "the editor knows which lines a test ran and which none did, and nothing of the lines not counted",
        lines
            .as_ref()
            .is_some_and(|(lines, stale)| *lines == expected() && !stale),
        format!("{lines:?}"),
    );
    check(
        "the line number column tints three lines as run and two as not run, each with its tooltip",
        drawn,
        format!("{:?}", tips(&view)),
    );
    let rows = project_window()
        .and_then(|c| crate::tests_panel::panel_of(&c))
        .and_then(|panel| panel.coverage_rows());
    check(
        "the Tests panel lists the file with the share of its lines a test ran",
        rows.as_deref() == Some(&[(FILE.to_string(), tf("{} %", &["60"]))][..]),
        format!("{rows:?}"),
    );
    if let Some(window) = view.window() {
        snapshot(&window, "coverage");
    }
    finish(SCENARIO);
}
