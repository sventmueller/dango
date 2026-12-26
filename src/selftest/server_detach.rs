//! The `server-detach` scenario (docs/phase-22.md, E287, E290), run twice in one home: the first launch opens a
//! terminal, whose shell then runs in the server, notes the shell's process number and quits as the user does, the
//! server going on; the second checks that the restored tab joins the same terminal, shows what it printed before the
//! quit and still talks to the same shell.

use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::helpers::{wait_until, window_of};
use super::{check, finish, give_up};
use crate::terminal::TerminalView;

mod agent;

const SCENARIO: &str = "server-detach";

fn record(root: &Path) -> PathBuf {
    root.join("server-terminal.txt")
}

fn terminal_of(root: &Path) -> Option<Retained<TerminalView>> {
    let controller = window_of(root)?;
    ide_ui_terminal::probe::state()
        .all()
        .into_iter()
        .find(|view| view.window_id().get() == controller.id().get())
}

fn screen_has(view: &TerminalView, text: &str) -> bool {
    view.with_session(|session| session.visible_text().iter().any(|line| line.contains(text)))
        .unwrap_or(false)
}

/// The number after `prefix` on the screen, as `echo prefix$$` prints it.
fn number_after(view: &TerminalView, prefix: &str) -> Option<String> {
    view.with_session(|session| {
        session.visible_text().iter().find_map(|line| {
            let at = line.find(prefix)? + prefix.len();
            let digits: String = line[at..].chars().take_while(char::is_ascii_digit).collect();
            (!digits.is_empty()).then_some(digits)
        })
    })
    .flatten()
}

pub(super) fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let root = super::debug::project(SCENARIO);
    let first_launch = std::env::var("IDE_SELFTEST_LAUNCH").as_deref() == Ok("quit");
    if !agent::prepare(&root, first_launch) {
        return give_up(SCENARIO, "the stand-in for claude is written");
    }
    if first_launch {
        crate::app::open_project(&crate::window::app(), mtm, root.clone());
        let probe = root.clone();
        wait_until(move || window_of(&probe).is_some(), move |_| first(root));
    } else {
        let probe = root.clone();
        wait_until(
            move || {
                let view = terminal_of(&probe);
                if let Some(view) = &view {
                    crate::terminal::wake(&crate::window::app(), view);
                }
                view.is_some_and(|view| view.joined().server.is_some())
            },
            move |ok| {
                check("the restored terminal joins a terminal of the server", ok, "");
                second(root);
            },
        );
    }
}

fn first(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder gets its window");
    };
    crate::terminal::open_tab(&controller, Some(&root));
    let probe = root.clone();
    wait_until(
        move || terminal_of(&probe).is_some_and(|view| view.joined().server.is_some() && view.is_started()),
        move |ok| {
            check("a new terminal's shell runs in the server", ok, "");
            let Some(view) = terminal_of(&root) else {
                return give_up(SCENARIO, "the terminal is open");
            };
            view.with_session(|session| session.write("echo before-quit-$$\n"));
            let probe = root.clone();
            wait_until(
                move || terminal_of(&probe).is_some_and(|view| number_after(&view, "before-quit-").is_some()),
                move |ok| {
                    check("the shell in the server answers", ok, "");
                    let pid = terminal_of(&root).and_then(|view| number_after(&view, "before-quit-"));
                    let id = terminal_of(&root).and_then(|view| view.joined().server);
                    let _ = std::fs::write(
                        record(&root),
                        format!("{}\n{}\n", id.unwrap_or(0), pid.unwrap_or_default()),
                    );
                    crate::probe::keep_server_on_quit(&crate::window::app());
                    agent::first(root, || finish(SCENARIO));
                },
            );
        },
    );
}

fn second(root: PathBuf) {
    let noted = std::fs::read_to_string(record(&root)).unwrap_or_default();
    let mut lines = noted.lines();
    let id: Option<u64> = lines.next().and_then(|line| line.parse().ok());
    let pid = lines.next().unwrap_or_default().to_string();
    let Some(view) = terminal_of(&root) else {
        return give_up(SCENARIO, "the terminal comes back");
    };
    check(
        "it is the terminal of the first launch",
        id.is_some() && view.joined().server == id,
        format!("{:?} against {id:?}", view.joined().server),
    );
    let before = format!("before-quit-{pid}");
    let probe = root.clone();
    wait_until(
        move || terminal_of(&probe).is_some_and(|view| screen_has(&view, &before)),
        move |ok| {
            check("what the shell printed before the quit shows again", ok, "");
            if let Some(view) = terminal_of(&root) {
                view.with_session(|session| session.write("echo after-launch-$$\n"));
            }
            let probe = root.clone();
            wait_until(
                move || terminal_of(&probe).is_some_and(|view| number_after(&view, "after-launch-").is_some()),
                move |ok| {
                    let again = terminal_of(&root).and_then(|view| number_after(&view, "after-launch-"));
                    check(
                        "the same shell answers after the launch",
                        ok && again.as_deref() == Some(pid.as_str()),
                        format!("{again:?} against {pid}"),
                    );
                    agent::second(root, || finish(SCENARIO));
                },
            );
        },
    );
}
