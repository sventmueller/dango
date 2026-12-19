//! The scenario's untrusted folder: a terminal tab the iPhone opens there opens the folder's window behind the others
//! (R161) and shows locked, and runs as the server's tab once the folder is trusted (E441).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use ide_server::TabOpening;
use ide_wire::{Call, NewWorkspace, Reply, TabEntry};
use objc2::rc::Retained;

use super::super::helpers::{self, wait_until};
use super::super::{check, finish, give_up, snapshot};
use super::{ASK, SCENARIO, ask, taken};
use crate::server_tabs::Local;
use crate::terminal::TerminalView;
use crate::window::WindowController;

const FOLDER: &str = "server-tabs-locked";

/// The terminal of the folder's window that shows the server's tab `tab`, and the window.
fn shown(root: &std::path::Path, tab: &str) -> Option<(Retained<WindowController>, Retained<TerminalView>)> {
    let cx = crate::context::app();
    let controller = helpers::window_of(root)?;
    let view = ide_ui_terminal::all_views().into_iter().find(|view| {
        view.window_id().get() == controller.id().get()
            && cx.server_tabs().tab_of(&Local::Terminal(view.id())).as_deref() == Some(tab)
    })?;
    Some((controller, view))
}

/// Saves a layout of the welcome page and a file in front for `root`, whose tabs the window gets out of sight.
fn keep_layout(root: &std::path::Path) {
    let layout = serde_json::json!({
        "tabs": [
            {"root": {"pane": {"documents": [{"kind": "welcome"}], "selected": 0}}},
            {"root": {"pane": {"documents": [{"kind": "editor", "path": root.join("notes.txt")}], "selected": 0}}},
        ],
        "selected": 1,
    });
    let saved = serde_json::from_value(layout).is_ok_and(|layout| ide_layout::save(root, &layout).is_ok());
    check("the untrusted folder has a saved layout", saved, "");
}

/// Whether a window of `controller` is in front of every other folder's.
fn in_front(controller: &WindowController) -> bool {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let cx = crate::context::app();
    let ordered = objc2_app_kit::NSApplication::sharedApplication(mtm).orderedWindows();
    (ordered.iter())
        .find(|window| cx.windows().all().iter().any(|other| other.owns_window(window)))
        .is_some_and(|first| controller.owns_window(&first))
}

/// The iPhone opens a terminal tab in a folder the server lists as not trusted.
pub(super) fn phone_opens() {
    let root = match helpers::make_project(FOLDER, &[("notes.txt", "Locked\n")]) {
        Ok(root) => root,
        Err(error) => return super::super::give_up_saying(SCENARIO, "the untrusted folder is made", error.to_string()),
    };
    keep_layout(&root);
    let folder = root.clone();
    let opened = ask(move |client| {
        let new = NewWorkspace {
            folder,
            name: None,
            make_folder: false,
            trust: false,
        };
        let Ok(Reply::Workspace(workspace)) = client.call(Call::CreateWorkspace(new), ASK) else {
            return None;
        };
        if workspace.trusted {
            let untrust = Call::TrustWorkspace {
                id: workspace.id.clone(),
                trusted: false,
            };
            client.call(untrust, ASK).ok()?;
        }
        let opening = TabOpening::Terminal { spec: None };
        match client.open_tab("selftest-locked", &workspace.id, opening, Some("Locked"), None, ASK) {
            ide_server::SessionOutcome::Answered(entry) => Some(entry),
            _ => None,
        }
    });
    let (probe, at) = (opened.clone(), root.clone());
    let raised = Rc::new(Cell::new(false));
    let seen = Rc::clone(&raised);
    wait_until(
        move || {
            if helpers::window_of(&at).is_some_and(|window| in_front(&window)) {
                seen.set(true);
            }
            let cx = crate::context::app();
            (taken(&probe).flatten())
                .and_then(|entry| shown(&at, &entry.id))
                .is_some_and(|(_, view)| crate::server_tabs::is_locked(&cx, view.id()))
        },
        move |ok| {
            let entry = taken(&opened).flatten();
            check(
                "a terminal tab in a folder not trusted opens its window and shows locked",
                ok,
                format!("{entry:?}"),
            );
            check("its window never came in front of the others", !raised.get(), "");
            let titles = helpers::window_of(&root).map(|window| crate::window::tab_titles(&window));
            check(
                "its window has the tabs of its layout and the server's",
                titles.as_ref().is_some_and(|titles| titles.len() == 3),
                format!("{titles:?}"),
            );
            let Some(entry) = entry.filter(|_| ok) else {
                return give_up(SCENARIO, "the locked terminal shows");
            };
            phone_opens_another(root, entry);
        },
    );
}

/// The iPhone opens a second tab in the folder, whose window stays behind the others.
fn phone_opens_another(root: PathBuf, first: TabEntry) {
    let Some(workspace) = crate::context::app().server_workspaces().entry_of(&root) else {
        return give_up(SCENARIO, "the untrusted folder is a workspace");
    };
    let _opened = ask(move |client| {
        let opening = TabOpening::Terminal { spec: None };
        let _ = client.open_tab("selftest-second", &workspace.id, opening, Some("Second"), None, ASK);
    });
    let raised = Rc::new(Cell::new(false));
    let (seen, at) = (Rc::clone(&raised), root.clone());
    wait_until(
        move || {
            helpers::window_of(&at).is_some_and(|window| {
                if in_front(&window) {
                    seen.set(true);
                }
                crate::window::tab_titles(&window).len() == 4
            })
        },
        move |ok| {
            check("a second tab opens in the window behind", ok, "");
            check("the second tab leaves the window behind", !raised.get(), "");
            trusts(root, first);
        },
    );
}

/// The user trusts the folder: the locked terminal starts as the server's tab.
fn trusts(root: PathBuf, entry: TabEntry) {
    let Some((controller, view)) = shown(&root, &entry.id) else {
        return give_up(SCENARIO, "the locked terminal shows");
    };
    check(
        "the window opened behind the others",
        !controller.window().is_some_and(|window| window.isKeyWindow()),
        "",
    );
    check("the locked terminal runs nothing", !view.is_started(), "");
    if let Some(window) = controller.window() {
        snapshot(&window, "server-tabs-locked");
    }
    crate::window::trust_folder(&controller, &root);
    wait_until(
        move || {
            let cx = crate::context::app();
            !crate::server_tabs::is_locked(&cx, view.id()) && view.joined().server.is_some()
        },
        move |ok| {
            check("once the folder is trusted it runs as the server's tab", ok, "");
            finish(SCENARIO);
        },
    );
}
