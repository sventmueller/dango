//! The `workspaces` scenario (E202): the workspaces' symbol stands first with its line under it; a second folder opened
//! as the user does joins the window as a workspace, which takes the first one's place while that one leaves the screen
//! with its tabs in their order and what runs in them; the panel lists both, shows another on a click, renames and
//! orders them; a folder that had tabs and a place of its own opens them without the window moving; closing all of a
//! workspace's tabs keeps it open with the welcome tab; "+" offers folders and a greyed remote workspace; removing one
//! closes only it, the close button the whole group; and switched off, a group comes apart into windows of their own.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_layout::{Editor, Layout, Node, Pane, Tab, WindowTab};
use ide_ui_common::workspace_host::AgentStatus;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSPasteboard, NSPasteboardTypeString};
use splat_i18n::t;

use super::helpers::on_screen as shown;
use super::helpers::open_folder as open;
use super::helpers::{self, wait_until, window_of};
use super::{check, finish, give_up, snapshot};
use crate::window::{self, Panel, WindowController, workspaces};

const SCENARIO: &str = "workspaces";
/// The files the second folder's tabs show.
const TABS: [&str; 3] = ["main.rs", "two.rs", "three.rs"];
/// How long the window must stay where it is once the second folder's tabs joined it.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Clone)]
struct Folders {
    a: PathBuf,
    b: PathBuf,
    /// A folder in a window of its own, so that closing the group does not close the app's last window, which quits.
    c: PathBuf,
}

fn folder(name: &str) -> PathBuf {
    let text = format!("// {name}\n");
    let root = helpers::make_project(name, &[("main.rs", &text)]).unwrap_or_else(|_| helpers::root(name));
    crate::trust::trust(&root);
    root.canonicalize().unwrap_or(root)
}

pub(super) fn run() {
    let folders = Folders {
        a: folder("workspace-a"),
        b: folder("workspace-b"),
        c: folder("workspace-c"),
    };
    open(&folders.a);
    let a = folders.a.clone();
    wait_until(move || window_of(&a).is_some(), move |_| first(folders));
}

fn rows(controller: &WindowController) -> Vec<String> {
    controller
        .workspace()
        .panel()
        .map(|panel| ide_ui_workspaces::probe::row_texts(&panel))
        .unwrap_or_default()
}

/// Whether the workspaces' symbol is the first of `symbols` but for that of the central workspace.
fn stands_first(symbols: &[Panel]) -> bool {
    symbols.iter().find(|panel| **panel != Panel::Central) == Some(&Panel::Workspaces)
}

/// The symbol stands first with its line, the panel lists the one folder, and "+" offers folders and a greyed remote.
fn first(f: Folders) {
    let Some(a) = window_of(&f.a) else {
        return give_up(SCENARIO, "the first folder opens in a window");
    };
    let symbols = crate::probe::shown_symbols(&a);
    check(
        "the workspaces' symbol stands first, with its line under it",
        stands_first(&symbols) && crate::probe::workspaces_rule_shown(&a),
        format!("{symbols:?}, line {}", crate::probe::workspaces_rule_shown(&a)),
    );
    a.sidebar().activate_panel(Panel::Workspaces);
    crate::terminal::open_tab(&a, None);
    let listed = rows(&a);
    check(
        "the panel lists the window's one workspace, which shows",
        listed.len() == 1 && listed[0].starts_with("*workspace-a"),
        format!("{listed:?}"),
    );
    let plus = a.workspace().panel().map(|panel| {
        (
            ide_ui_workspaces::probe::has_plus(&panel),
            ide_ui_workspaces::probe::plus_menu(&panel),
        )
    });
    let (has_plus, items) = plus.unwrap_or_default();
    let choose = items.iter().any(|(title, on)| title == t("Ordner wählen …") && *on);
    let remote = items
        .iter()
        .any(|(title, on)| title == t("Entfernter Rechner …") && *on);
    check(
        "the title row has \"+\", which offers a folder and a remote workspace",
        has_plus && choose && remote,
        format!("{items:?}"),
    );
    if let Some(window) = a.window() {
        snapshot(&window, "workspaces-one");
    }
    let tabs = crate::probe::tab_titles(&a);
    let place = crate::probe::screen_frame(&a);
    keep_tabs_and_place(&a, &f.b);
    open(&f.b);
    let b = f.b.clone();
    let frames = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&frames);
    seen.borrow_mut()
        .extend(window_of(&b).and_then(|w| crate::probe::screen_frame(&w)));
    wait_until(
        move || {
            window_of(&b).is_some_and(|w| {
                seen.borrow_mut().extend(crate::probe::screen_frame(&w));
                shown(&w) && crate::probe::tab_titles(&w).len() == TABS.len()
            })
        },
        move |opened| {
            // The tab group settles its windows' sizes within the frames after the last tab joined it.
            let (watched, folder) = (Rc::clone(&frames), f.b.clone());
            let stays_put = move || {
                let frame = window_of(&folder).and_then(|w| crate::probe::screen_frame(&w));
                watched.borrow_mut().extend(frame);
                frame == place
            };
            helpers::stays(SETTLE, stays_put, move |_| {
                check(
                    "the window stays where it is while the tabs of a folder with a place of its own open",
                    opened && place.is_some() && frames.borrow().iter().all(|frame| Some(*frame) == place),
                    format!("opened {opened}, {place:?}, then {:?}", frames.borrow()),
                );
                joined(f, tabs, place);
            });
        },
    );
}

/// Gives `folder` the tabs it had when it closed and a saved frame that differs from `controller`'s window.
fn keep_tabs_and_place(controller: &WindowController, folder: &Path) {
    let tab = |name: &str| {
        let path = folder.join(name);
        let _ = std::fs::write(&path, "// tab\n");
        Tab::new(&Editor { path }).map(|tab| WindowTab {
            root: Node::Pane(Pane {
                documents: vec![tab],
                selected: 0,
            }),
        })
    };
    let layout = Layout {
        tabs: TABS.into_iter().filter_map(tab).collect(),
        selected: Some(0),
    };
    let saved = ide_layout::save(folder, &layout);
    check("the second folder has saved tabs", saved.is_ok(), format!("{saved:?}"));
    if let Some(window) = controller.window() {
        let place = window.frame();
        let mut other = place;
        other.origin.x += 60.0;
        other.size.width -= 140.0;
        other.size.height -= 90.0;
        window.setFrame_display(other, false);
        window.saveFrameUsingName(&crate::util::ns(&format!("ProjectWindow {}", folder.display())));
        window.setFrame_display(place, false);
    }
}

/// Takes the pictures of `controller`'s window with the red dot in its selected row, plain and emphasized as with the
/// keyboard.
fn picture_with_dot(controller: &WindowController) {
    let (Some(window), Some(tab), Some(panel)) = (
        controller.window(),
        controller.tabs().selected(),
        controller.workspace().panel(),
    ) else {
        return helpers::gone();
    };
    let shown = |panel: &ide_ui_workspaces::panel::WorkspacesPanel| {
        let statuses = ide_ui_workspaces::probe::row_statuses(panel);
        ide_ui_workspaces::probe::row_texts(panel)
            .iter()
            .position(|text| text.starts_with('*'))
            .and_then(|row| statuses.get(row).copied())
    };
    controller.tabs().set_status(tab, AgentStatus::Waiting);
    let waiting = shown(&panel);
    snapshot(&window, "workspaces-dot");
    controller.tabs().set_status(tab, AgentStatus::Idle);
    let quiet = shown(&panel);
    check(
        "a tab's dot reaches its workspace's row at once, red when it comes and gone when it goes",
        waiting == Some(ide_ui_workspaces::panel::Status::Waiting)
            && quiet == Some(ide_ui_workspaces::panel::Status::Quiet),
        format!("{waiting:?}, then {quiet:?}"),
    );
}

/// The second folder joined as a workspace at the first one's place, which left the screen.
fn joined(f: Folders, tabs: Vec<String>, place: Option<objc2_foundation::NSRect>) {
    let (Some(a), Some(b)) = (window_of(&f.a), window_of(&f.b)) else {
        return give_up(SCENARIO, "both folders have a window");
    };
    let (folders, front) = crate::probe::workspace_folders(&b);
    check(
        "a folder opened as the user does joins the window as a workspace after the one that showed, and shows",
        folders == [Some(f.a.clone()), Some(f.b.clone())] && front.as_deref() == Some(&*f.b),
        format!("{folders:?}, showing {front:?}"),
    );
    check(
        "the workspace that showed leaves the screen and the Window menu, and the new one takes its place",
        a.workspace().is_away()
            && crate::probe::windows_on_screen(&a) == 0
            && !crate::probe::listed_in_window_menu(&a)
            && crate::probe::screen_frame(&b) == place,
        format!(
            "away {}, on screen {}, listed {}, {:?} → {:?}",
            a.workspace().is_away(),
            crate::probe::windows_on_screen(&a),
            crate::probe::listed_in_window_menu(&a),
            place,
            crate::probe::screen_frame(&b)
        ),
    );
    let listed = rows(&b);
    check(
        "the panel of the new workspace lists both, the new one selected",
        listed.len() == 2 && listed[0].starts_with("workspace-a") && listed[1].starts_with("*workspace-b"),
        format!("{listed:?}"),
    );
    picture_with_dot(&b);
    if let Some(panel) = b.workspace().panel() {
        ide_ui_workspaces::probe::click_row(&panel, 0);
    }
    let probe = f.a.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|w| shown(&w)),
        move |_| switched_back(f, tabs),
    );
}

/// A click on the first row brings it back with its tabs in their order, and what runs in them kept running.
fn switched_back(f: Folders, tabs: Vec<String>) {
    let (Some(a), Some(b)) = (window_of(&f.a), window_of(&f.b)) else {
        return give_up(SCENARIO, "both folders have a window");
    };
    let now = crate::probe::tab_titles(&a);
    // A terminal's title follows its shell, so the order is read by where the welcome tab stands.
    let welcome = |titles: &[String]| titles.iter().position(|title| title == t("Willkommen"));
    check(
        "a click on a row shows that workspace with its tabs in their order, and the other leaves the screen",
        shown(&a)
            && b.workspace().is_away()
            && crate::probe::windows_on_screen(&b) == 0
            && now.len() == tabs.len()
            && welcome(&now) == welcome(&tabs),
        format!("tabs {tabs:?} → {now:?}, other away {}", b.workspace().is_away()),
    );
    check(
        "the terminal of the workspace off screen kept its tab",
        now.len() == 2,
        format!("{now:?}"),
    );
    let extra = f.b.join("four.rs");
    let _ = std::fs::write(&extra, "// four\n");
    b.tabs().open_file(&extra);
    check(
        "a file opened in a workspace off screen leaves it off screen",
        b.workspace().is_away() && crate::probe::windows_on_screen(&b) == 0 && shown(&a),
        format!(
            "away {}, on screen {}",
            b.workspace().is_away(),
            crate::probe::windows_on_screen(&b)
        ),
    );
    let front = crate::probe::tab_titles(&b).iter().position(|title| title == TABS[0]);
    if let Some(id) = front.and_then(|at| b.tabs().ids().get(at).copied()) {
        b.tabs().close(id);
    }
    check(
        "closing the tab in front of a workspace off screen leaves it off screen",
        front.is_some() && b.workspace().is_away() && crate::probe::windows_on_screen(&b) == 0 && shown(&a),
        format!(
            "{front:?}, away {}, on screen {}",
            b.workspace().is_away(),
            crate::probe::windows_on_screen(&b)
        ),
    );
    if let Some(panel) = a.workspace().panel() {
        ide_ui_workspaces::probe::click_row(&panel, 1);
    }
    let probe = f.b.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|w| shown(&w)),
        move |_| back_with_new_tab(f),
    );
}

/// The workspace in which a tab opened while it was off screen comes back with that tab where the one in front was,
/// which closed.
fn back_with_new_tab(f: Folders) {
    let (Some(a), Some(b)) = (window_of(&f.a), window_of(&f.b)) else {
        return give_up(SCENARIO, "both folders have a window");
    };
    let titles = crate::probe::tab_titles(&b);
    check(
        "a workspace comes back with the tab that opened while it was off screen, after the tab in front",
        shown(&b) && a.workspace().is_away() && titles == ["four.rs", TABS[1], TABS[2]],
        format!("{titles:?}"),
    );
    if let Some(panel) = b.workspace().panel() {
        ide_ui_workspaces::probe::click_row(&panel, 0);
    }
    let probe = f.a.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|w| shown(&w)),
        move |_| arrange(f),
    );
}

/// Renames, copies and orders the workspaces, then closes the first one's tabs.
fn arrange(f: Folders) {
    let Some(a) = window_of(&f.a) else {
        return give_up(SCENARIO, "the first folder has a window");
    };
    from_context_menu(&a, &f.a);
    let moved = a
        .workspace()
        .panel()
        .is_some_and(|panel| ide_ui_workspaces::probe::drop_row(&panel, 0, 2));
    let (folders, _) = crate::probe::workspace_folders(&a);
    check(
        "dragging a row orders the workspaces",
        moved && folders == [Some(f.b.clone()), Some(f.a.clone())],
        format!("{folders:?}"),
    );
    let snapshot = ide_ui_companion::snapshot(a.context().companion(), "Mac", "selftest");
    let listed: Vec<_> = crate::window::workspaces::rows(&a)
        .iter()
        .map(|row| row.title.clone())
        .collect();
    let published: Vec<_> = snapshot
        .workspaces
        .iter()
        .filter(|workspace| listed.contains(&workspace.name))
        .map(|workspace| workspace.name.as_str())
        .collect();
    check(
        "the companion snapshot follows the reordered workspace sidebar",
        published == listed,
        format!("{published:?} / {listed:?}"),
    );
    for id in a.tabs().ids() {
        a.tabs().close(id);
    }
    let probe = f.a.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|a| only_welcome(&a)),
        move |kept| tabs_closed(f, kept),
    );
}

/// A row's context menu renames the workspace, an empty name going back to the folder's, and copies its path.
fn from_context_menu(a: &WindowController, folder: &Path) {
    let Some(panel) = a.workspace().panel() else {
        return check("the window has the workspaces panel", false, "");
    };
    let items = ide_ui_workspaces::probe::context_items(&panel, 0);
    check(
        "a row's context menu renames, reveals, copies the path and removes",
        items
            == [
                t("Arbeitsbereich umbenennen …"),
                t("Im Finder zeigen"),
                t("Pfad kopieren"),
                t("Arbeitsbereich entfernen"),
            ]
            && ide_ui_workspaces::probe::context_items(&panel, 9).is_empty(),
        format!("{items:?}"),
    );
    let rename = t("Arbeitsbereich umbenennen …");
    helpers::answer_when_shown(NSAlertFirstButtonReturn, Some("Kunde"));
    let named = ide_ui_workspaces::probe::press_context_item(&panel, 0, rename);
    let renamed = rows(a);
    helpers::answer_when_shown(NSAlertFirstButtonReturn, Some(" "));
    let emptied = ide_ui_workspaces::probe::press_context_item(&panel, 0, rename);
    let reset = rows(a);
    check(
        "a workspace takes a name of its own from its context menu, and an empty one goes back to the folder's",
        named
            && emptied
            && renamed.first().is_some_and(|row| row.starts_with("*Kunde"))
            && reset.first().is_some_and(|row| row.starts_with("*workspace-a")),
        format!("{renamed:?} → {reset:?}"),
    );
    let copied = ide_ui_workspaces::probe::press_context_item(&panel, 0, t("Pfad kopieren"));
    // SAFETY: The constant is a static string AppKit defines.
    let text =
        unsafe { NSPasteboard::generalPasteboard().stringForType(NSPasteboardTypeString) }.map(|text| text.to_string());
    check(
        "a row's context menu copies the workspace's folder",
        copied && text.as_deref() == Some(&*folder.to_string_lossy()),
        format!("{text:?}"),
    );
}

/// Closing every tab of a workspace keeps it with the welcome page, in its group and on screen.
fn tabs_closed(f: Folders, kept: bool) {
    let Some(a) = window_of(&f.a) else {
        check(
            "closing every tab of a workspace keeps the workspace",
            false,
            "the workspace closed",
        );
        return give_up(SCENARIO, "the workspace stays");
    };
    let (folders, front) = crate::probe::workspace_folders(&a);
    check(
        "closing every tab of a workspace keeps it on screen and in its group, with the welcome tab",
        kept && shown(&a) && folders.len() == 2 && front.as_deref() == Some(&*f.a),
        format!(
            "tabs {:?}, {folders:?}, showing {front:?}",
            crate::probe::tab_titles(&a)
        ),
    );
    let title = crate::probe::welcome_seen(&a).map(|seen| seen.title);
    check(
        "the welcome tab of a workspace with a folder is the project's start page",
        title.as_deref() == Some("workspace-a"),
        format!("{title:?}"),
    );
    if let Some(window) = a.window() {
        snapshot(&window, "workspaces-welcome");
    }
    tab_closed_by(f, Closing::OwnButton);
}

fn only_welcome(controller: &WindowController) -> bool {
    crate::probe::tab_titles(controller) == [t("Willkommen")]
}

/// How the last tab of a workspace goes.
#[derive(Clone, Copy, Debug)]
enum Closing {
    /// As the tab's own close button asks its window, which no click on the window's close button tells.
    OwnButton,
    /// Its window closes without asking.
    Dropped,
}

/// Leaves the workspace a terminal as its only tab and closes that tab `how`; the welcome tab takes its place either way.
fn tab_closed_by(f: Folders, how: Closing) {
    let Some(a) = window_of(&f.a) else {
        return give_up(SCENARIO, "the workspace stays");
    };
    let welcome = a.tabs().ids();
    crate::terminal::open_tab(&a, None);
    for id in welcome {
        a.tabs().close(id);
    }
    check(
        "the terminal is the workspace's only tab",
        crate::probe::tab_titles(&a).len() == 1 && !only_welcome(&a),
        format!("{:?}", crate::probe::tab_titles(&a)),
    );
    match how {
        Closing::OwnButton => crate::probe::close_front_tab_window(&a),
        Closing::Dropped => crate::probe::drop_front_tab_window(&a),
    }
    let probe = f.a.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|a| only_welcome(&a) && shown(&a)),
        move |kept| {
            let folders = window_of(&f.a).map(|a| crate::probe::workspace_folders(&a).0.len());
            check(
                match how {
                    Closing::OwnButton => "closing the last tab by its own button opens the welcome tab",
                    Closing::Dropped => "a last tab whose window closes gives way to the welcome tab",
                },
                kept && folders == Some(2),
                format!("{folders:?} workspaces"),
            );
            match how {
                Closing::OwnButton => tab_closed_by(f, Closing::Dropped),
                Closing::Dropped => step_on(f),
            }
        },
    );
}

fn step_on(f: Folders) {
    let Some(a) = window_of(&f.a) else {
        return give_up(SCENARIO, "the workspace stays");
    };
    workspaces::step(&a, 1);
    let probe = f.b.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|w| shown(&w)),
        move |stepped| {
            check("the next workspace shows from the Window menu", stepped, "");
            remove_hidden(f);
        },
    );
}

/// Removing the workspace off screen closes only it.
fn remove_hidden(f: Folders) {
    let Some(a) = window_of(&f.a) else {
        return give_up(SCENARIO, "the first workspace is open");
    };
    a.workspace().remove();
    let (probe_a, probe_b) = (f.a.clone(), f.b.clone());
    wait_until(
        move || window_of(&probe_a).is_none() && window_of(&probe_b).is_some_and(|w| shown(&w)),
        move |removed| {
            let rows = window_of(&f.b).map(|b| rows(&b)).unwrap_or_default();
            check(
                "removing a workspace closes only it, and the other shows alone in the list",
                removed && rows.len() == 1,
                format!("{rows:?}"),
            );
            open(&f.a);
            let probe = f.a.clone();
            wait_until(
                move || window_of(&probe).is_some_and(|w| shown(&w)),
                move |_| close_group(f),
            );
        },
    );
}

/// The close button closes the whole group.
fn close_group(f: Folders) {
    let Some(a) = window_of(&f.a) else {
        return give_up(SCENARIO, "the first folder joins again");
    };
    let before = crate::probe::workspace_folders(&a).0.len();
    let clicked = a.id();
    if let Some(mtm) = MainThreadMarker::new() {
        helpers::open_beside(mtm, &f.c);
    }
    let _ = crate::probe::click_close_button(&a);
    let (probe_a, probe_b) = (f.a.clone(), f.b.clone());
    wait_until(
        move || window_of(&probe_a).is_none() && window_of(&probe_b).is_none(),
        move |closed| {
            check(
                "the close button closes every workspace of the window",
                before == 2 && closed,
                format!(
                    "{before} workspaces, open {:?}, the one clicked {clicked:?}, there now {:?}",
                    window::open_projects(&crate::window::app()),
                    window_of(&f.a).map(|w| (w.id(), w.workspace().is_away(), crate::probe::tab_titles(&w))),
                ),
            );
            open(&f.a);
            let probe = f.a.clone();
            wait_until(
                move || window_of(&probe).is_some(),
                move |_| {
                    open(&f.b);
                    let probe = f.b.clone();
                    wait_until(
                        move || window_of(&probe).is_some_and(|w| shown(&w)),
                        move |_| switch_off(f),
                    );
                },
            );
        },
    );
}

/// Switched off, the group comes apart into two windows and the symbol and its line go; on again, they come back.
fn switch_off(f: Folders) {
    let cx = crate::window::app();
    workspaces::set_enabled(&cx, false);
    let (Some(a), Some(b)) = (window_of(&f.a), window_of(&f.b)) else {
        return give_up(SCENARIO, "both folders have a window");
    };
    check(
        "switched off, a group comes apart into windows of their own, and the symbol and its line go",
        shown(&a)
            && shown(&b)
            && cx.workspaces().all().is_empty()
            && !crate::probe::shown_symbols(&b).contains(&Panel::Workspaces)
            && !crate::probe::workspaces_rule_shown(&b)
            && crate::probe::screen_frame(&a) != crate::probe::screen_frame(&b),
        format!(
            "a shown {}, b shown {}, groups {}, symbols {:?}, line {}",
            shown(&a),
            shown(&b),
            cx.workspaces().all().len(),
            crate::probe::shown_symbols(&b),
            crate::probe::workspaces_rule_shown(&b)
        ),
    );
    if let Some(window) = b.window() {
        snapshot(&window, "workspaces-off");
    }
    workspaces::set_enabled(&cx, true);
    check(
        "switched on again, the symbol and its line come back",
        stands_first(&crate::probe::shown_symbols(&b)) && crate::probe::workspaces_rule_shown(&b),
        format!("{:?}", crate::probe::shown_symbols(&b)),
    );
    let _ = crate::probe::click_close_button(&a);
    let probe = f.a.clone();
    wait_until(move || window_of(&probe).is_none(), |_| finish(SCENARIO));
}
