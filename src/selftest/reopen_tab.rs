//! The `reopen-tab` scenario (E563): closed tabs come back last first where they stood, an editor with its cursor and
//! its first line on screen, past a file that is gone; a document alone in its pane splits the window again; a terminal
//! comes back as a new shell in its folder and an AI thread with its session; and with nothing left to bring back the
//! command is greyed out.

use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSMenuItemValidation};
use objc2_foundation::NSRange;

use super::helpers::tab_of_file as tab_of;
use super::{check, finish, helpers};
use crate::selftest::helpers::editor_in;
use crate::window::panes::Side;
use crate::window::{TabId, WindowController};

const SCENARIO: &str = "reopen-tab";
const PROJECT: &str = "reopen-tab-project";
const SESSION: &str = "51e1f7e5-0000-4000-8000-0000000000dd";
/// The line of the cursor in the long file, and the first one on screen.
const CURSOR: usize = 130;
const TOP: usize = 120;

fn window_of(root: &Path) -> Option<Retained<WindowController>> {
    helpers::window_or_give_up(SCENARIO, root)
}

/// Where line `line` of the long file starts, whose lines have nine characters and a break.
fn start_of(line: usize) -> usize {
    line * 10
}

pub(super) fn run() {
    let long: String = (0..300).map(|line| format!("line {line:04}\n")).collect();
    let files = [
        ("a.txt", long.as_str()),
        ("b.txt", "b\n"),
        ("c.txt", "c\n"),
        ("d.txt", "d\n"),
        ("sub/e.txt", "e\n"),
    ];
    helpers::open_project(SCENARIO, PROJECT, &files, |controller| {
        let root = helpers::root(PROJECT);
        let welcome = controller.tabs().selected();
        for name in ["a.txt", "b.txt", "c.txt"] {
            controller.tabs().open_file(&root.join(name));
        }
        if let Some(welcome) = welcome {
            controller.tabs().close(welcome);
        }
        helpers::when_drawn(root, closed);
    });
}

fn close(controller: &WindowController, root: &Path, name: &str) {
    if let Some(id) = tab_of(controller, root, name) {
        controller.tabs().close(id);
    }
}

/// Reopens a tab as the File menu does; whether its item was enabled.
fn reopen(controller: &WindowController) -> bool {
    let action = sel!(ideReopenClosedTab:);
    let item = helpers::menu_item(controller.mtm(), action, |_| true);
    let enabled = item.is_some_and(|item| controller.validateMenuItem(&item));
    if enabled {
        let app = NSApplication::sharedApplication(controller.mtm());
        // SAFETY: An action the window controller answers, sent to it with no sender, as its menu item sends it.
        unsafe { app.sendAction_to_from(action, Some(controller), None) };
    }
    enabled
}

fn tabs(controller: &WindowController) -> String {
    let tabs: Vec<String> = (crate::probe::window_tabs(controller).iter())
        .map(|tab| tab.join("+"))
        .collect();
    tabs.join(" ")
}

fn closed(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    if let Some(view) = editor_in(&controller, &root.join("a.txt")) {
        view.setSelectedRange(NSRange::new(start_of(CURSOR), 4));
        ide_ui_editor::probe::scroll_to_byte(&view, start_of(TOP));
    }
    let nothing_yet = reopen(&controller);
    close(&controller, &root, "a.txt");
    close(&controller, &root, "b.txt");
    let left = tabs(&controller);
    reopen(&controller);
    let first = tabs(&controller);
    reopen(&controller);
    let second = tabs(&controller);
    check(
        "closed tabs come back last first where they stood, and a welcome page is none of them",
        !nothing_yet && left == "c.txt" && first == "b.txt c.txt" && second == "a.txt b.txt c.txt",
        format!("enabled before {nothing_yet}; {left} → {first} → {second}"),
    );
    let (at, file) = (root.clone(), root.join("a.txt"));
    helpers::wait_until(
        move || {
            helpers::window_of(&at)
                .and_then(|controller| editor_in(&controller, &file))
                .is_some_and(|view| ide_ui_editor::top_byte(&view).is_some_and(|top| top > 0))
        },
        move |_| helpers::when_drawn(root, seen_again),
    );
}

fn seen_again(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    let seen = editor_in(&controller, &root.join("a.txt")).map(|view| {
        let selected = view.selectedRange();
        (selected.location, selected.length, ide_ui_editor::top_byte(&view))
    });
    check(
        "an editor comes back with its selection and its first line on screen",
        seen == Some((start_of(CURSOR), 4, Some(start_of(TOP)))),
        format!("{seen:?}"),
    );
    close(&controller, &root, "c.txt");
    close(&controller, &root, "b.txt");
    let gone = std::fs::remove_file(root.join("c.txt"));
    reopen(&controller);
    let back = tabs(&controller);
    let tried = reopen(&controller);
    check(
        "a file that is gone is left out, and then there is nothing to bring back",
        gone.is_ok() && back == "a.txt b.txt" && tried && tabs(&controller) == back && !reopen(&controller),
        format!("{back} → {}", tabs(&controller)),
    );
    split(root);
}

/// A document alone in its pane closes the split, which comes back with it.
fn split(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    crate::probe::split_pane(&controller, Side::Right);
    controller.tabs().open_file(&root.join("d.txt"));
    let before = crate::probe::pane_shape(&controller);
    close(&controller, &root, "d.txt");
    let apart = tabs(&controller);
    reopen(&controller);
    let after = crate::probe::pane_shape(&controller);
    check(
        "a document that was alone in its pane splits the window again",
        before == "H([a.txt, b.txt*] [d.txt]!)" && apart == "a.txt b.txt" && after == before,
        format!("{before} → {apart} → {after}"),
    );
    helpers::when_drawn(root, processes);
}

fn processes(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    let folder = root.join("sub");
    crate::terminal::open_tab(&controller, Some(&folder));
    let shell = controller.tabs().selected();
    let replayed = super::panels::replay_agent(&controller, SESSION);
    let agent = controller.tabs().selected();
    let before = crate::probe::pane_shape(&controller);
    for id in [shell, agent].into_iter().flatten() {
        controller.tabs().close(id);
    }
    // A closed AI tab ends its session one turn of the run loop later.
    helpers::wait_on(
        root,
        |controller| !has_session(controller),
        move |root, ended| processes_again(root, folder, shell, before, replayed && ended),
    );
}

fn has_session(controller: &WindowController) -> bool {
    (ide_ui_agent::of_workspace(&ide_ui_agent::state(), controller).iter())
        .any(|tab| tab.session_id().as_deref() == Some(SESSION))
}

fn processes_again(root: PathBuf, folder: PathBuf, shell: Option<TabId>, before: String, ended: bool) {
    let Some(controller) = window_of(&root) else {
        return helpers::gone();
    };
    reopen(&controller);
    let thread = has_session(&controller);
    reopen(&controller);
    let terminal = controller.tabs().selected();
    let there = terminal.and_then(|id| crate::terminal::folder_of_tab(&controller, id));
    let after = crate::probe::pane_shape(&controller).replace(['*', '!'], "");
    check(
        "an AI thread comes back with its session and a terminal as a new shell in its folder, both in their pane",
        ended
            && thread
            && terminal != shell
            && there.as_ref() == Some(&folder)
            && after == before.replace(['*', '!'], ""),
        format!(
            "replayed and ended {ended}, thread {thread}, terminal {shell:?} → {terminal:?} in {there:?}; {before} → \
             {after}"
        ),
    );
    helpers::picture_of(&root, "reopen-tab");
    finish(SCENARIO);
}
