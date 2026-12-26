//! The `workspaces-server-tabs` scenario (E202, R161), run twice in one home with the server going on between: the
//! first launch sets up workspaces in one window, the last of which has a terminal tab the server keeps, and quits
//! with the first one showing; the second checks that the last one never shows while the launch puts the workspaces
//! back, although the server lists its tab before, and that its tab is the server's once they all are.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_server::TabOpening;
use objc2::MainThreadMarker;

use super::helpers::{self, wait_until, window_of};
use super::server_tabs::{ask, taken};
use super::{check, finish, give_up};
use crate::server_tabs::Local;
use crate::window::{WindowController, workspaces};

const SCENARIO: &str = "workspaces-server-tabs";
const FOLDERS: [&str; 6] = ["late-a", "late-b", "late-c", "late-d", "late-e", "late-f"];
const ASK: std::time::Duration = std::time::Duration::from_secs(10);

fn folder(name: &str) -> PathBuf {
    let root = helpers::make_project(name, &[("README.md", "# Late\n")]).unwrap_or_else(|_| helpers::root(name));
    crate::trust::trust(&root);
    root
}

fn shown(controller: &WindowController) -> bool {
    crate::probe::windows_on_screen(controller) > 0
}

/// The server's tabs the terminals of `folder`'s window show, none for a terminal that is not the server's.
fn terminals(folder: &Path) -> Vec<Option<String>> {
    let Some(controller) = window_of(folder) else {
        return Vec::new();
    };
    let cx = crate::window::app();
    ide_ui_terminal::probe::state()
        .all()
        .into_iter()
        .filter(|view| view.window_id().get() == controller.id().get())
        .map(|view| cx.server_tabs().tab_of(&Local::Terminal(view.id())))
        .collect()
}

pub(super) fn run() {
    let folders: Vec<PathBuf> = FOLDERS.into_iter().map(folder).collect();
    if std::env::var("IDE_SELFTEST_LAUNCH").as_deref() == Ok("quit") {
        set_up(folders, 0);
    } else {
        comes_back(folders);
    }
}

/// Opens the folders one after the other, each joining the window as a workspace.
fn set_up(folders: Vec<PathBuf>, next: usize) {
    let Some(folder) = folders.get(next).cloned() else {
        return phone_opens(folders);
    };
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::window::app(), mtm, folder.clone());
    }
    wait_until(
        move || window_of(&folder).is_some_and(|window| shown(&window)),
        move |_| set_up(folders, next + 1),
    );
}

/// The iPhone opens a terminal tab in the last workspace, which the server keeps.
fn phone_opens(folders: Vec<PathBuf>) {
    let last = folders[folders.len() - 1].clone();
    let Some(workspace) = crate::window::app().server_workspaces().entry_of(&last) else {
        return give_up(SCENARIO, "the last folder is a workspace of the server");
    };
    let _opened = ask(move |client| {
        let opening = TabOpening::Terminal { spec: None };
        let _ = client.open_tab("selftest-late", &workspace.id, opening, Some("Late"), None, ASK);
    });
    wait_until(
        move || matches!(&terminals(&last)[..], [Some(_)]),
        move |ok| {
            check("the last workspace shows the server's tab", ok, "");
            let Some(first) = window_of(&folders[0]) else {
                return give_up(SCENARIO, "the first workspace is open");
            };
            workspaces::show(&first);
            crate::probe::keep_server_on_quit(&crate::window::app());
            let probe = first.clone();
            wait_until(move || shown(&probe), |_| finish(SCENARIO));
        },
    );
}

fn comes_back(folders: Vec<PathBuf>) {
    let last = folders[folders.len() - 1].clone();
    let flashed = Rc::new(Cell::new(false));
    let (seen, probe, all) = (Rc::clone(&flashed), last.clone(), folders.clone());
    // Asked for at once, as a running server's answer comes while the workspaces are still to come back.
    let listed = ask(move |client| client.tabs(None, ASK).is_ok());
    wait_until(
        move || {
            crate::server_tabs::follow(&crate::window::app());
            if window_of(&probe).is_some_and(|window| shown(&window)) {
                seen.set(true);
            }
            let back = all
                .iter()
                .all(|folder| window_of(folder).is_some_and(|window| window.workspace().is_away() || shown(&window)));
            back && matches!(&terminals(&probe)[..], [Some(_)])
        },
        move |ok| {
            check(
                "the last workspace comes back with the server's tab once",
                ok,
                format!("{:?}, asked the server {:?}", terminals(&last), taken(&listed)),
            );
            check(
                "a workspace whose tab the server lists does not show while the launch puts it back",
                !flashed.get(),
                "",
            );
            let (order, front) = window_of(&folders[0])
                .map(|first| crate::probe::workspace_folders(&first))
                .unwrap_or_default();
            check(
                "every workspace is back in its place, the one that showed in front",
                order == folders.iter().cloned().map(Some).collect::<Vec<_>>()
                    && front.as_deref() == Some(&*folders[0])
                    && window_of(&last).is_some_and(|window| window.workspace().is_away()),
                format!("{order:?}, showing {front:?}"),
            );
            finish(SCENARIO);
        },
    );
}
