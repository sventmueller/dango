//! The `terminal-links` scenario (E348, E349): a command run in a subfolder prints `src/main.rs:2:5: error: x` and
//! fails; after the shell went back up, ⌘-click on that line still opens the subfolder's file at line 2, column 5, as
//! the path is read in the folder of the command that printed it, and the editor marks the place with the source
//! "Terminal". The same command run again in the same folder, successful now, takes the mark away.

use std::path::PathBuf;
use std::time::Duration;

use objc2::rc::Retained;
use objc2_app_kit::{NSEventModifierFlags, NSEventType};
use splat_i18n::t;

use super::helpers::{self, wait_within};
use super::{check, finish, give_up, snapshot};
use crate::editor::{self, EditorTextView};
use crate::terminal::TerminalView;
use crate::window::WindowController;
use ide_ui_terminal::probe::TerminalProbe;

const SCENARIO: &str = "terminal-links";
const PROJECT: &str = "terminal-links-project";
const TARGET: &str = "sub/src/main.rs";
const PRINTED: &str = "src/main.rs:2:5: error: x";
/// Fails with the error while `broken` is there, and succeeds once it is gone.
const SCRIPT: &str = "if [ -e broken ]; then echo 'src/main.rs:2:5: error: x'; exit 1; fi\necho fine\n";
const SOURCE: &str = "fn main() {\n    let value = 1;\n}\n";
/// The shell's commands, which a busy Mac starts slowly.
const STEP: Duration = Duration::from_secs(15);

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn controller() -> Option<Retained<WindowController>> {
    helpers::window_of(&root())
}

fn target() -> PathBuf {
    root().join(TARGET)
}

fn editor_view() -> Option<Retained<EditorTextView>> {
    editor::editor_for(&*controller()?, &target())
}

/// The marks the editor of the target shows from the terminal, each as its range.
fn terminal_marks(view: &EditorTextView) -> Vec<std::ops::Range<usize>> {
    ide_ui_lsp::probe::sourced_marks_of(view)
        .into_iter()
        .filter(|(_, source, _)| source.as_deref() == Some(t("Terminal")))
        .map(|(range, _, _)| range)
        .collect()
}

/// Types `command` into the terminal `id` and calls `then` once the shell is back at a prompt.
fn run_command(id: u64, command: &str, then: impl FnOnce(bool) + 'static) {
    let Some(view) = ide_ui_terminal::probe::view(id) else {
        return give_up(SCENARIO, "the terminal is open");
    };
    let before = view.prompts();
    view.type_text(&format!("{command}\r"));
    wait_within(
        STEP,
        move || ide_ui_terminal::probe::view(id).is_some_and(|view| view.prompts() > before),
        then,
    );
}

pub(crate) fn run() {
    helpers::open_project(
        SCENARIO,
        PROJECT,
        &[
            (TARGET, SOURCE),
            ("src/main.rs", SOURCE),
            ("sub/check.sh", SCRIPT),
            ("sub/broken", ""),
        ],
        opened,
    );
}

fn opened(controller: Retained<WindowController>) {
    crate::terminal::open_tab(&controller, None);
    let Some((id, _)) = ide_ui_terminal::probe::latest() else {
        return give_up(SCENARIO, "a terminal opens");
    };
    wait_within(
        Duration::from_secs(25),
        move || ide_ui_terminal::probe::view(id).is_some_and(|view| view.prompts() > 0),
        move |started| {
            check("the shell of the terminal starts", started, "");
            run_command(id, "cd sub", move |_| {
                run_command(id, "sh check.sh", move |failed| {
                    run_command(id, "cd ..", move |back| {
                        check("the failing command runs in the subfolder", failed && back, "");
                        link(id);
                    });
                });
            });
        },
    );
}

/// The screen line that shows the printed error.
fn printed_line(view: &TerminalView) -> Option<usize> {
    view.visible_lines().iter().position(|line| line.trim_end() == PRINTED)
}

/// ⌘-click on the printed place opens the subfolder's file there, though the shell is back in the folder above.
fn link(id: u64) {
    let Some(view) = ide_ui_terminal::probe::view(id) else {
        return give_up(SCENARIO, "the terminal is open");
    };
    let Some(line) = printed_line(&view) else {
        return give_up(SCENARIO, "the failed command's error shows in the terminal");
    };
    let point = ide_terminal::Point { line, column: 3 };
    let resolved = ide_ui_terminal::probe::link_target(&view, point);
    check(
        "the printed path resolves in the folder of the command that printed it, not where the shell is now",
        resolved.as_deref().and_then(|p| p.canonicalize().ok()) == Some(target()),
        format!("{resolved:?}"),
    );
    let at = view.cell_center(point);
    view.mouse(NSEventType::LeftMouseDown, at, NSEventModifierFlags::Command);
    view.mouse(NSEventType::LeftMouseUp, at, NSEventModifierFlags::Command);
    let place = || {
        editor_view().is_some_and(|editor| {
            let start = editor.line_start(1).unwrap_or(0) + 4;
            editor.selectedRange().location == start && terminal_marks(&editor).iter().any(|r| r.start == start)
        })
    };
    wait_within(STEP, place, move |opened| {
        let editor = editor_view();
        let marks = editor.as_deref().map(terminal_marks).unwrap_or_default();
        let selected = editor.as_deref().map(|e| e.selectedRange().location);
        check(
            "⌘-click opens the file at line 2, column 5, where the editor shows a mark from \"Terminal\"",
            opened,
            format!("selection at {selected:?}, marks {marks:?}"),
        );
        if let Some(window) = controller().and_then(|c| c.window()) {
            snapshot(&window, "terminal-links");
        }
        rerun(id);
    });
}

/// The same command in the same folder, successful now, takes the mark away.
fn rerun(id: u64) {
    if let Err(error) = std::fs::remove_file(root().join("sub/broken")) {
        return super::give_up_saying(SCENARIO, "the command is made to succeed", error.to_string());
    }
    run_command(id, "cd sub", move |_| {
        run_command(id, "sh check.sh", move |ran| {
            wait_within(
                STEP,
                || editor_view().is_some_and(|editor| terminal_marks(&editor).is_empty()),
                move |cleared| {
                    let marks = editor_view().map(|e| terminal_marks(&e)).unwrap_or_default();
                    check(
                        "a successful run of the same command in the same folder takes the mark away",
                        ran && cleared,
                        format!("{marks:?}"),
                    );
                    if let Some(window) = controller().and_then(|c| c.window()) {
                        snapshot(&window, "terminal-links-cleared");
                    }
                    finish(SCENARIO);
                },
            );
        });
    });
}
