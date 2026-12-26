//! The `tasks` scenario (E374): the Debug menu's "Task ausführen …" offers the tasks of the folder's settings, its
//! `.vscode/tasks.json` and the user's own in a palette; the one chosen runs in a terminal tab named after it, and
//! "Letzten Task wiederholen", enabled only once a task ran, runs it again. A task whose variable needs an open file
//! says so instead of starting, and a folder without tasks, or with a broken file, says where tasks go.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_terminal::palette;
use ide_ui_terminal::probe::state;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSApplication, NSMenu, NSMenuItem};
use splat_i18n::{t, tf};

use super::helpers::{self, answer_alert_saying, wait_until};
use super::{check, finish, give_up, give_up_saying};
use crate::window::WindowController;

const NAME: &str = "tasks";
const RUNS: &str = "Schreiben";
const NEEDS_FILE: &str = "Ohne Datei";
const IMPORTED: &str = "Importiert";
const OWN: &str = "Eigener Task";
const WRITTEN: &str = "ran.txt";

const PROJECT_TASKS: &str = r#"{"tasks": [
    {"label": "Schreiben", "type": "shell", "command": "echo ran >> ran.txt"},
    {"label": "Ohne Datei", "type": "process", "command": "echo", "args": ["${file}"]}
]}"#;
const VSCODE_TASKS: &str = r#"{"version": "2.0.0", "tasks": [
    // VS Code's own file, with a comment
    {"label": "Importiert", "type": "shell", "command": "echo imported"}
]}"#;
const OWN_TASKS: &str = r#"[{"label": "Eigener Task", "command": "echo own"}]"#;

pub(crate) fn run() {
    let root = match helpers::make_project("tasks-project", &[(".vscode/tasks.json", VSCODE_TASKS)]) {
        Ok(root) => root,
        Err(error) => return give_up_saying(NAME, "the scenario's folder is made", error.to_string()),
    };
    let project_dir = ide_core::identity().project_dir(&root);
    let data_dir = ide_core::paths::data_dir();
    let written = std::fs::create_dir_all(&project_dir)
        .and_then(|()| std::fs::write(project_dir.join(ide_project::tasks::FILE), PROJECT_TASKS))
        .and_then(|()| std::fs::create_dir_all(&data_dir))
        .and_then(|()| std::fs::write(data_dir.join(ide_project::tasks::FILE), OWN_TASKS));
    if let Err(error) = written {
        return give_up_saying(NAME, "the tasks files are written", error.to_string());
    }
    let root = helpers::open_trusted(&root);
    helpers::wait_for_window(&root.clone(), move |controller| match controller {
        Some(controller) => offered(controller, root),
        None => give_up(NAME, "the folder opens in a window"),
    });
}

/// The Debug menu's item with `action`, found in the menu bar, with the menu it is in.
fn item(action: Sel) -> Option<(Retained<NSMenu>, Retained<NSMenuItem>)> {
    let mtm = MainThreadMarker::new()?;
    find(NSApplication::sharedApplication(mtm).mainMenu()?, action)
}

fn find(menu: Retained<NSMenu>, action: Sel) -> Option<(Retained<NSMenu>, Retained<NSMenuItem>)> {
    let found = menu.itemArray().iter().find(|item| item.action() == Some(action));
    if let Some(item) = found {
        return Some((menu, item));
    }
    menu.itemArray().iter().find_map(|item| find(item.submenu()?, action))
}

/// Whether the menu item with `action` is enabled once its menu validated it.
fn enabled(action: Sel) -> bool {
    item(action).is_some_and(|(menu, item)| {
        menu.update();
        item.isEnabled()
    })
}

/// Chooses the menu item with `action` as a click would; whether there is one.
fn perform(action: Sel) -> bool {
    let Some((menu, item)) = item(action) else { return false };
    menu.performActionForItemAtIndex(menu.indexOfItem(&item));
    true
}

fn written(root: &Path) -> usize {
    std::fs::read_to_string(root.join(WRITTEN)).map_or(0, |text| text.lines().count())
}

fn named(controller: &WindowController, label: &str) -> usize {
    crate::probe::tab_titles(controller)
        .iter()
        .filter(|title| title.as_str() == label)
        .count()
}

fn offered(controller: Retained<WindowController>, root: PathBuf) {
    check(
        "Task ausführen is enabled in a folder's window, Letzten Task wiederholen only once a task ran",
        enabled(sel!(ideRunTask:)) && !enabled(sel!(ideRunLastTask:)),
        format!(
            "run {}, again {}",
            enabled(sel!(ideRunTask:)),
            enabled(sel!(ideRunLastTask:))
        ),
    );
    perform(sel!(ideRunTask:));
    wait_until(
        || palette::is_open(&state()),
        move |shown| listed(controller, root, shown),
    );
}

fn listed(controller: Retained<WindowController>, root: PathBuf, shown: bool) {
    let listed = ide_ui_terminal::probe::palette::drive("", false);
    check(
        "the palette offers the folder's tasks, the imported ones and the user's own",
        shown
            && [RUNS, NEEDS_FILE, IMPORTED, OWN]
                .iter()
                .all(|label| listed.iter().any(|title| title == label)),
        format!("shown {shown}, {listed:?}"),
    );
    let (tabs, titled) = (crate::probe::tab_count(&controller), named(&controller, RUNS));
    let found = ide_ui_terminal::probe::palette::drive(RUNS, true);
    let closed = !palette::is_open(&state());
    let opened = controller.clone();
    wait_until(
        move || crate::probe::tab_count(&opened) > tabs,
        move |shown| {
            // A shell may name its tab itself once it runs, so the name is read as the tab opens.
            let named_so = named(&controller, RUNS) == titled + 1;
            check(
                "the chosen task opens a terminal tab named after it, and the palette closes",
                shown && named_so && closed && found.first().map(String::as_str) == Some(RUNS),
                format!(
                    "{found:?}, closed {closed}, tabs {:?}",
                    crate::probe::tab_titles(&controller)
                ),
            );
            let ran = root.clone();
            wait_until(
                move || written(&ran) == 1,
                move |ok| {
                    check(
                        "the task's line runs in the terminal's shell, in the folder",
                        ok,
                        format!("{} lines", written(&root)),
                    );
                    again(controller, root);
                },
            );
        },
    );
}

fn again(controller: Retained<WindowController>, root: PathBuf) {
    let can = enabled(sel!(ideRunLastTask:));
    let titled = named(&controller, RUNS);
    let ran = perform(sel!(ideRunLastTask:));
    let opened = controller.clone();
    wait_until(
        move || named(&opened, RUNS) == titled + 1,
        move |named_so| ran_again(controller, root, can && ran, named_so),
    );
}

fn ran_again(controller: Retained<WindowController>, root: PathBuf, ran: bool, named_so: bool) {
    let wrote = root.clone();
    wait_until(
        move || written(&wrote) == 2,
        move |ok| {
            check(
                "Letzten Task wiederholen is enabled after a task ran and runs it again in a new terminal named after it",
                ran && named_so && ok,
                format!(
                    "enabled and run {ran}, named {named_so}, {} lines, tabs {:?}",
                    written(&root),
                    crate::probe::tab_titles(&controller)
                ),
            );
            refused(root);
        },
    );
}

/// A task whose variable needs an open file, run with a terminal in front.
fn refused(root: PathBuf) {
    let why = tf("{} braucht eine offene Datei.", &["${file}"]);
    let message = tf("Der Task „{}“ startet nicht: {}", &[NEEDS_FILE, &why]);
    let answered = answer_alert_saying(message, NSAlertFirstButtonReturn);
    perform(sel!(ideRunTask:));
    wait_until(|| palette::is_open(&state()), move |_| refusal(root, answered));
}

fn refusal(root: PathBuf, answered: Rc<Cell<bool>>) {
    let found = ide_ui_terminal::probe::palette::drive(NEEDS_FILE, true);
    let seen = Rc::clone(&answered);
    wait_until(
        move || seen.get(),
        move |ok| {
            check(
                "a task whose variable needs an open file says so instead of starting",
                ok && found.first().map(String::as_str) == Some(NEEDS_FILE),
                format!("answered {}, {found:?}", answered.get()),
            );
            broken(&root);
        },
    );
}

/// A broken tasks file and then none at all: no palette, an alert that says so.
fn broken(root: &Path) {
    let project = ide_core::identity().project_dir(root).join(ide_project::tasks::FILE);
    let _ = std::fs::write(&project, "{ kaputt");
    let _ = std::fs::remove_file(root.join(".vscode").join(ide_project::tasks::FILE));
    let _ = std::fs::remove_file(ide_core::paths::data_dir().join(ide_project::tasks::FILE));
    let what = "a broken tasks file and no other tasks: an alert instead of the palette";
    without_tasks(what, move || {
        let _ = std::fs::remove_file(&project);
        let what = "a folder without tasks gets an alert that says where tasks go";
        without_tasks(what, || finish(NAME));
    });
}

fn without_tasks(what: &'static str, then: impl FnOnce() + 'static) {
    let answered = answer_alert_saying(t("Keine Tasks").to_string(), NSAlertFirstButtonReturn);
    perform(sel!(ideRunTask:));
    let seen = Rc::clone(&answered);
    wait_until(
        move || seen.get() && super::helpers::no_alert(),
        move |ok| {
            check(
                what,
                ok && !palette::is_open(&state()),
                format!("answered {}", answered.get()),
            );
            then();
        },
    );
}
