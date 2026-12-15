//! The `workspaces-restore` scenario (E202, E64), run twice in one home: the first launch sets up four workspaces in
//! one window, the second one renamed and showing, the third one with its tabs closed, the fourth untrusted, and closes
//! the app's last window with its close button, which quits as in Tapa; the second checks that the group comes back
//! exactly so: its order, the name, the workspace that shows on screen with the others off screen, the one whose tabs
//! closed with the welcome tab, and the untrusted one asking whether to trust its folder only once it shows, and the
//! first one, off screen, keeping the order of its tabs although the one in front came back before the others.

use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use splat_i18n::t;

use super::helpers::{self, wait_until, window_of};
use super::{check, finish, finish_by, give_up};
use crate::window::{WindowController, workspaces};

const SCENARIO: &str = "workspaces-restore";
const NAME: &str = "Kunde";
const FILES: [&str; 2] = ["main.rs", "lib.rs"];

fn folder(name: &str, trusted: bool) -> PathBuf {
    let root = helpers::make_project(name, &[(FILES[0], "fn main() {}\n"), (FILES[1], "pub fn f() {}\n")])
        .unwrap_or_else(|_| helpers::root(name));
    if trusted {
        crate::project::trust(&root);
    }
    root.canonicalize().unwrap_or(root)
}

fn open(folder: &Path) {
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, folder.to_path_buf());
    }
}

fn shown(controller: &WindowController) -> bool {
    !controller.workspace().is_away() && crate::window::windows_on_screen(controller) > 0
}

pub(super) fn run() {
    let folders = [
        folder("kept-a", true),
        folder("kept-b", true),
        folder("kept-c", true),
        folder("kept-untrusted", false),
    ];
    if std::env::var("IDE_SELFTEST_LAUNCH").as_deref() == Ok("quit") {
        set_up(folders, 0);
    } else {
        let front = folders[1].clone();
        wait_until(move || window_of(&front).is_some(), move |_| listed_at_once(folders));
    }
}

/// As soon as the workspace that shows is back, its panel lists every workspace, also those still to come back.
fn listed_at_once(folders: [PathBuf; 4]) {
    let rows = window_of(&folders[1])
        .and_then(|b| b.workspace().panel())
        .map(|panel| panel.row_texts())
        .unwrap_or_default();
    check(
        "the panel lists all workspaces at once, not one after the other as they come back",
        rows.len() == 4,
        format!("{rows:?}"),
    );
    let probe = folders.clone();
    wait_until(
        move || probe.iter().all(|folder| window_of(folder).is_some()),
        move |_| came_back(folders),
    );
}

/// Opens the folders one after the other, each joining the window as a workspace.
fn set_up(folders: [PathBuf; 4], next: usize) {
    let Some(folder) = folders.get(next).cloned() else {
        return arrange(folders);
    };
    open(&folder);
    wait_until(
        move || window_of(&folder).is_some_and(|w| shown(&w)),
        move |_| {
            if next == 0 {
                open_files(&folders[0]);
            }
            set_up(folders, next + 1)
        },
    );
}

/// The welcome tab and both files in their own tabs, the middle one in front, so that it comes back before the others.
fn open_files(folder: &Path) {
    let Some(controller) = window_of(folder) else {
        return give_up(SCENARIO, "the first folder is open");
    };
    for file in FILES {
        controller.open_file(&folder.join(file));
    }
    controller.select_tab(&folder.join(FILES[0]).to_string_lossy());
    check(
        "the first workspace has the welcome tab and both files in their order",
        crate::window::window_tabs(&controller) == expected_tabs(),
        format!("{:?}", crate::window::window_tabs(&controller)),
    );
}

fn expected_tabs() -> Vec<Vec<String>> {
    std::iter::once(t("Willkommen"))
        .chain(FILES)
        .map(|title| vec![title.to_string()])
        .collect()
}

/// Names the second workspace, closes every tab of the third, shows the second and closes the window.
fn arrange(folders: [PathBuf; 4]) {
    let [a, b, c, d] = &folders;
    let (Some(_), Some(b_window), Some(c_window)) = (window_of(a), window_of(b), window_of(c)) else {
        return give_up(SCENARIO, "each folder joins the window");
    };
    for id in c_window.tab_ids() {
        c_window.close_tab(id);
    }
    workspaces::rename(&b_window, NAME);
    let named = workspaces::title_bars(&b_window);
    workspaces::rename(&b_window, "");
    let reset = workspaces::title_bars(&b_window);
    workspaces::rename(&b_window, NAME);
    let folder_name = b.file_name().unwrap_or_default().to_string_lossy();
    let all_show = |bars: &[(String, String)], name: &str| {
        let path = crate::app::display_path(b);
        !bars.is_empty() && bars.iter().all(|(title, below)| title == name && *below == path)
    };
    check(
        "the title bar of every tab follows the workspace's name, an empty one going back to the folder's",
        all_show(&named, NAME) && all_show(&reset, &folder_name),
        format!("{named:?} → {reset:?}"),
    );
    workspaces::show(&b_window);
    let (order, front) = crate::window::workspace_folders(&b_window);
    check(
        "the first launch has the four workspaces in one window, the second one showing",
        order == [Some(a.clone()), Some(b.clone()), Some(c.clone()), Some(d.clone())] && front.as_deref() == Some(&**b),
        format!("{order:?}, showing {front:?}"),
    );
    let probe = c.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|c| crate::window::tab_titles(&c) == [t("Willkommen")]),
        move |_| {
            let Some(b_window) = window_of(&folders[1]) else {
                return give_up(SCENARIO, "the middle workspace is open");
            };
            check(
                "closing the app's last window quits it",
                workspaces::closes_app_instead(&b_window),
                "",
            );
            finish_by(SCENARIO, |_| {
                crate::window::click_close_button(&b_window);
            });
        },
    );
}

/// The group came back as it was left.
fn came_back(folders: [PathBuf; 4]) {
    let [a, b, c, d] = &folders;
    let (Some(a_window), Some(b_window), Some(c_window), Some(d_window)) =
        (window_of(a), window_of(b), window_of(c), window_of(d))
    else {
        return give_up(SCENARIO, "every workspace comes back");
    };
    let (order, front) = crate::window::workspace_folders(&b_window);
    check(
        "the workspaces come back in one window in their order",
        order == [Some(a.clone()), Some(b.clone()), Some(c.clone()), Some(d.clone())],
        format!("{order:?}"),
    );
    check(
        "the workspace that showed shows again, the others are off screen",
        front.as_deref() == Some(&**b)
            && shown(&b_window)
            && a_window.workspace().is_away()
            && c_window.workspace().is_away()
            && d_window.workspace().is_away(),
        format!(
            "showing {front:?}, b on screen {}, a away {}, c away {}",
            shown(&b_window),
            a_window.workspace().is_away(),
            c_window.workspace().is_away()
        ),
    );
    check(
        "the name the user gave a workspace comes back",
        workspaces::name_of(&b_window).as_deref() == Some(NAME),
        format!("{:?}", workspaces::name_of(&b_window)),
    );
    let bars = workspaces::title_bars(&b_window);
    check(
        "the title bar of every tab shows the name that came back",
        !bars.is_empty() && bars.iter().all(|(title, _)| title == NAME),
        format!("{bars:?}"),
    );
    check(
        "a workspace whose tabs all closed comes back with the welcome tab",
        crate::window::tab_titles(&c_window) == [t("Willkommen")],
        format!("{:?}", crate::window::tab_titles(&c_window)),
    );
    let rows = b_window
        .workspace()
        .panel()
        .map(|panel| panel.row_texts())
        .unwrap_or_default();
    check(
        "the panel lists them as they were, the named one showing",
        rows.len() == 4 && rows[1].starts_with(&format!("*{NAME}")),
        format!("{rows:?}"),
    );
    let asked = |controller: &WindowController| {
        controller
            .window()
            .and_then(|window| window.attachedSheet())
            .is_some_and(|sheet| sheet.isVisible())
    };
    // No sheet shows at all: the workspace that shows asks nothing, and the one off screen must not show its own.
    let off_screen = MainThreadMarker::new().is_some_and(|mtm| {
        objc2_app_kit::NSApplication::sharedApplication(mtm)
            .windows()
            .iter()
            .any(|window| window.isSheet() && window.isVisible())
    });
    check(
        "an untrusted workspace off screen shows no question while it is away",
        !off_screen,
        "",
    );
    workspaces::show(&d_window);
    let probe = d.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|d| shown(&d) && asked(&d)),
        move |shown_with_question| {
            check(
                "showing an untrusted workspace asks whether to trust its folder",
                shown_with_question,
                "",
            );
            kept_order(folders);
        },
    );
}

/// The tabs of a workspace off screen that open after the one in front take their place in its order, not the end.
fn kept_order(folders: [PathBuf; 4]) {
    let probe = folders[0].clone();
    wait_until(
        move || window_of(&probe).is_some_and(|a| !a.restoring().later()),
        move |_| {
            let tabs = window_of(&folders[0])
                .map(|a| crate::window::window_tabs(&a))
                .unwrap_or_default();
            check(
                "a workspace off screen keeps the order of its tabs, the one in front among them",
                tabs == expected_tabs(),
                format!("{tabs:?}"),
            );
            finish(SCENARIO);
        },
    );
}
