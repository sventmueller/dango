//! Breakpoints the user sets and removes while the program is still built, which the session gets once it starts.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use super::{SCENARIO, check, controller_paused, debug, front, give_up, script, wait_until};
use crate::selftest::finish;

/// The breakpoint removed during the build, the one set then, and the one that stays; lines from 0.
const REMOVED: usize = 3;
const ADDED: usize = 1;
const KEPT: usize = 5;
/// How long the adapter holds the launch back, so that the program does not run past a line before its breakpoint came.
const LAUNCH_MS: u64 = 500;

fn paused_line(root: &Path) -> Option<usize> {
    let seen = front(root).and_then(|controller| debug::seen(&controller))?;
    seen.paused.map(|(_, line)| line)
}

pub(super) fn run(root: PathBuf) {
    let Some(controller) = front(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let file = root.join("src/main.rs");
    let slow = ide_dap::fake::Script {
        launch_delay_ms: LAUNCH_MS,
        ..script(&root)
    };
    let (built, build) = mpsc::channel::<()>();
    debug::start_fake_after(&controller, slow, move || {
        // The sender goes once the breakpoints are changed, which ends the build.
        let _ = build.recv();
    });
    debug::toggle_breakpoint(&controller, &file, REMOVED);
    debug::toggle_breakpoint(&controller, &file, ADDED);
    let seen = debug::seen(&controller).unwrap_or_default();
    let lines: Vec<usize> = seen.breakpoints.iter().map(|(_, line, _)| *line).collect();
    drop(built);
    let probe = root.clone();
    wait_until(
        move || controller_paused(&probe),
        move |_| {
            let first = paused_line(&root);
            if let Some(controller) = front(&root) {
                debug::run(&controller, debug::Command::Continue);
            }
            let probe = root.clone();
            wait_until(
                move || paused_line(&probe).is_some_and(|line| Some(line) != first),
                move |_| {
                    let second = paused_line(&root);
                    check(
                        "a breakpoint set while the program is built stops it, and one removed then does not",
                        lines == [ADDED, KEPT] && first == Some(ADDED) && second == Some(KEPT),
                        format!("breakpoints {lines:?}, stopped at {first:?}, then {second:?}"),
                    );
                    if let Some(controller) = front(&root) {
                        debug::run(&controller, debug::Command::Stop);
                    }
                    finish(SCENARIO);
                },
            );
        },
    );
}
