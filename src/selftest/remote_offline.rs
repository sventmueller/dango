//! The `remote-offline` scenario (E202): what a remote workspace does in a window without its machine. "+" of the
//! workspaces panel opens one on a machine no name resolves to, beside the folder, and its row's context menu
//! disconnects, connects again and edits where it connects to. With workspaces off, the File menu opens one in a window
//! of its own. The `remote` scenario covers a machine that answers.

use std::path::Path;
use std::rc::Rc;

use ide_remote::State;
use ide_ui_remote::Remote;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::NSApplication;
use splat_i18n::t;

use super::helpers::{self, wait_until, window_of};
use super::{check, finish, give_up};
use crate::window::{self, Panel, WindowController, remote_of, workspaces};

const SCENARIO: &str = "remote-offline";
/// The sheet's values: host, port, user, password and folder; `.invalid` never resolves (RFC 6761).
const MACHINE: [&str; 5] = ["server.invalid", "", "dev", "", "/srv/app"];

pub(super) fn run() {
    let root = helpers::make_project("remote-offline", &[("main.rs", "fn main() {}\n")])
        .unwrap_or_else(|_| helpers::root("remote-offline"));
    crate::project::trust(&root);
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, root.clone());
    }
    let probe = root.clone();
    wait_until(move || window_of(&probe).is_some(), move |_| ask(&root));
}

fn remote_window() -> Option<Retained<WindowController>> {
    window::open_windows().into_iter().find(|w| remote_of(w).is_some())
}

/// Opens a remote workspace from "+" of the folder's workspaces panel.
fn ask(root: &Path) {
    let Some(local) = window_of(root) else {
        return give_up(SCENARIO, "a folder opens in a window");
    };
    local.sidebar().activate_panel(Panel::Workspaces);
    workspaces::ask_for_machine(&local);
    let filled = crate::context::app().remotes().fill_shown(Some(&MACHINE));
    check("a sheet asks for the machine", filled, MACHINE[0]);
    wait_until(
        move || remote_window().is_some(),
        move |ok| {
            if ok {
                opened();
            } else {
                give_up(SCENARIO, "the remote workspace opens in the folder's group");
            }
        },
    );
}

/// The row of the remote workspace and what its context menu does to the connection.
fn opened() {
    let (Some(controller), Some(remote)) = (remote_window(), remote_window().and_then(|w| remote_of(&w))) else {
        return give_up(SCENARIO, "the remote workspace opens");
    };
    let Some(panel) = controller.workspace().panel() else {
        return give_up(SCENARIO, "the remote workspace's window has the workspaces panel");
    };
    let rows = panel.row_texts();
    check(
        "the panel lists the remote workspace after the folder, with its account",
        rows.len() == 2 && rows[1].contains(&remote.target().account()),
        format!("{rows:?}"),
    );
    check(
        "a remote row's menu has its connection",
        panel.press_context_item(1, t("Trennen")),
        format!("{:?}", panel.context_items(1)),
    );
    check(
        "disconnecting closes the connection",
        remote.state() == State::Closed,
        format!("{:?}", remote.state()),
    );
    panel.press_context_item(1, t("Neu verbinden"));
    check(
        "connecting again opens it anew",
        remote.state() != State::Closed,
        format!("{:?}", remote.state()),
    );
    let (probe, window) = (Rc::clone(&remote), controller.retain());
    wait_until(
        move || failed_with_sheet(&probe, &window),
        move |_| failed(&controller, &remote),
    );
}

/// The failure says so in a sheet of the window, then the connection goes elsewhere.
fn failed(controller: &WindowController, remote: &Rc<Remote>) {
    check(
        "a connection that fails says so in a sheet of its window",
        failed_with_sheet(remote, controller),
        format!("{:?}", remote.state()),
    );
    end_sheets(controller);
    let (window, own) = (controller.retain(), Rc::clone(remote));
    super::remote_server::run(controller, remote, move || edit(&window, &own));
}

/// The row's "Edit Connection" asks where the workspace connects to from now on.
fn edit(controller: &WindowController, remote: &Rc<Remote>) {
    let Some(panel) = controller.workspace().panel() else {
        return give_up(SCENARIO, "the remote workspace's window has the workspaces panel");
    };
    let before = remote.target();
    panel.press_context_item(1, t("Verbindung bearbeiten …"));
    let elsewhere = ["server.invalid", "2222", "dev", "", "/srv/other"];
    let filled = crate::context::app().remotes().fill_shown(Some(&elsewhere));
    check(
        "editing the connection asks where it goes and keeps the answer",
        filled && remote.target() != before,
        format!("{:?} → {:?}", before.destination(), remote.target().destination()),
    );
    // The new connection fails as well; a sheet that comes after the quit began would keep the app open.
    let (probe, controller) = (Rc::clone(remote), controller.retain());
    let window = controller.clone();
    wait_until(
        move || failed_with_sheet(&probe, &window),
        move |_| {
            end_sheets(&controller);
            alone();
        },
    );
}

/// With workspaces off, the File menu opens a remote folder in a window of its own, since no panel offers it then.
fn alone() {
    let cx = crate::context::app();
    workspaces::set_enabled(&cx, false);
    let title = t("Ordner auf entferntem Rechner öffnen …");
    let file = MainThreadMarker::new()
        .and_then(|mtm| NSApplication::sharedApplication(mtm).mainMenu())
        .and_then(|main| main.itemWithTitle(&crate::util::ns(t("Ablage"))))
        .and_then(|item| item.submenu());
    let index = file
        .as_ref()
        .map_or(-1, |menu| menu.indexOfItemWithTitle(&crate::util::ns(title)));
    check("the File menu opens a folder on a remote computer", index >= 0, title);
    if let Some(menu) = file.filter(|_| index >= 0) {
        menu.performActionForItemAtIndex(index);
    }
    let machine = ["other.invalid", "", "dev", "", "/srv/alone"];
    let filled = cx.remotes().fill_shown(Some(&machine));
    check("it asks for the machine in a sheet", filled, machine[0]);
    let opened = || {
        window::open_windows()
            .into_iter()
            .find(|w| remote_of(w).is_some_and(|r| r.target().destination().contains("other.invalid")))
    };
    wait_until(
        move || opened().is_some(),
        move |ok| {
            let Some(controller) = opened().filter(|_| ok) else {
                return give_up(SCENARIO, "the remote folder opens with workspaces off");
            };
            check(
                "with workspaces off it opens in a window of its own, in no group",
                crate::context::app().workspaces().all().is_empty()
                    && controller.window().is_some_and(|w| w.isVisible()),
                format!("{} groups", crate::context::app().workspaces().all().len()),
            );
            let Some(remote) = remote_of(&controller) else {
                return give_up(SCENARIO, "the window works on the remote machine");
            };
            let window = controller.clone();
            wait_until(
                move || failed_with_sheet(&remote, &window),
                move |_| {
                    end_sheets(&controller);
                    finish(SCENARIO);
                },
            );
        },
    );
}

fn failed_with_sheet(remote: &Remote, controller: &WindowController) -> bool {
    matches!(remote.state(), State::Failed(_)) && controller.window().is_some_and(|w| w.attachedSheet().is_some())
}

fn end_sheets(controller: &WindowController) {
    if let Some(window) = controller.window()
        && let Some(sheet) = window.attachedSheet()
    {
        window.endSheet(&sheet);
    }
}
