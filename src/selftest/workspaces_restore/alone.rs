//! The `workspaces-alone` scenario, run twice in one home: the one workspace of a window, without a folder, takes the
//! name the user gives it, and has it again after a quit. A file is open in it, as a window without a folder comes back
//! only with one.

use crate::selftest::helpers::{self, wait_until};
use crate::selftest::{check, finish, first_window, give_up, give_up_saying};
use crate::window::workspaces;

const SCENARIO: &str = "workspaces-alone";
const NAME: &str = "Notizen";
const FILE: &str = "notes.txt";

/// The name each title bar of the first window shows.
fn names() -> Vec<String> {
    let bars = first_window().map(|controller| crate::probe::title_bars(&controller));
    bars.unwrap_or_default().into_iter().map(|(title, _)| title).collect()
}

fn named() -> bool {
    let names = names();
    !names.is_empty() && names.iter().all(|name| name == NAME)
}

pub(crate) fn run() {
    if std::env::var("IDE_SELFTEST_LAUNCH").as_deref() != Ok("quit") {
        return wait_until(named, |back| {
            check(
                "a workspace alone in its window has its name again after a quit",
                back,
                format!("{:?}", names()),
            );
            finish(SCENARIO);
        });
    }
    let Some(controller) = first_window() else {
        return give_up(SCENARIO, "a window opens");
    };
    let file = ide_core::paths::home().join(FILE);
    if let Err(error) = std::fs::write(&file, "one\n") {
        return give_up_saying(SCENARIO, "the file is written", error.to_string());
    }
    controller.tabs().open_file(&file);
    let open = || first_window().is_some_and(|controller| helpers::editor(&controller, FILE).is_some());
    wait_until(open, |_| rename());
}

fn rename() {
    let Some(controller) = first_window() else {
        return give_up(SCENARIO, "the window stays open");
    };
    let before = names();
    workspaces::rename(&controller, NAME);
    let rows = (controller.workspace().panel())
        .map(|panel| ide_ui_workspaces::probe::row_texts(&panel))
        .unwrap_or_default();
    check(
        "a workspace without a folder, alone in its window, takes the name the user gives it",
        controller.folder().project().is_none()
            && !before.iter().any(|name| name == NAME)
            && named()
            && rows.iter().any(|row| row.contains(NAME)),
        format!("{before:?} → {:?}, listed {rows:?}", names()),
    );
    helpers::next_turn(|| finish(SCENARIO));
}
