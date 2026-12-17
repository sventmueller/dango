//! The scenario's untrusted folder: a terminal tab the iPhone opens there opens the folder's window behind the others
//! (R161) and shows locked, and runs as the server's tab once the folder is trusted (E441).

use std::path::PathBuf;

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

/// The iPhone opens a terminal tab in a folder the server lists as not trusted.
pub(super) fn phone_opens() {
    let root = match helpers::make_project(FOLDER, &[("README.md", "# Locked\n")]) {
        Ok(root) => root,
        Err(error) => return super::super::give_up_saying(SCENARIO, "the untrusted folder is made", error.to_string()),
    };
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
    wait_until(
        move || {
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
            let Some(entry) = entry.filter(|_| ok) else {
                return give_up(SCENARIO, "the locked terminal shows");
            };
            trusts(root, entry);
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
