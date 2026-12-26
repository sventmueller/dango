//! The `server-tabs` scenario, "iPhone öffnet, Mac zeigt" (docs/phase-30.md, E437–E439, stage 4): with the folder's
//! window open, a call to the server opens a terminal tab in its workspace as the iPhone does, and the window shows it
//! running the server's terminal under the server's title; a terminal the Mac opens is the server's tab; the tab the
//! server closes leaves the window, and the one the Mac closes leaves the server's list. A terminal tab the iPhone
//! opens in a folder not trusted opens its window behind the others (R161) and shows locked until the folder is
//! trusted, then runs as the server's tab (E441).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_server::{Client, TabOpening};
use ide_wire::TabEntry;
use objc2::rc::Retained;

use super::helpers::{self, wait_until};
use super::{check, give_up, snapshot};
use crate::server_tabs::Local;
use crate::terminal::TerminalView;
use crate::window::{TabId, WindowController};

mod locked;

const SCENARIO: &str = "server-tabs";
const ASK: Duration = Duration::from_secs(10);

/// What a call made off the main thread found, once it did.
pub(super) type Found<T> = Arc<Mutex<Option<T>>>;

/// Makes `call` with the app's server off the main thread; what it found lands in the result.
pub(super) fn ask<T: Send + 'static>(call: impl FnOnce(&Client) -> T + Send + 'static) -> Found<T> {
    let found: Found<T> = Arc::default();
    let Some(client) = crate::window::app().server().client() else {
        return found;
    };
    let into = Arc::clone(&found);
    crate::server_link::off_main(move || {
        let answer = call(&client);
        *into.lock_ignoring_poison() = Some(answer);
    });
    found
}

pub(super) fn taken<T: Clone>(found: &Found<T>) -> Option<T> {
    found.lock_ignoring_poison().clone()
}

/// The terminal of `controller`'s window that runs the server's terminal `terminal`.
fn showing(controller: &WindowController, terminal: Option<u64>) -> Option<Retained<TerminalView>> {
    let cx = crate::window::app();
    let documents = controller.tabs().ids();
    ide_ui_terminal::probe::state().all().into_iter().find(|view| {
        let open = cx
            .terminals()
            .tab_of(view.id())
            .is_some_and(|tab| documents.contains(&tab));
        open && terminal.is_some() && view.joined().server == terminal
    })
}

pub(super) fn run() {
    helpers::open_project(SCENARIO, "server-tabs", &[("README.md", "# Tabs\n")], opened);
}

fn opened(controller: Retained<WindowController>) {
    let root = helpers::root("server-tabs");
    let probe = root.clone();
    wait_until(
        move || {
            let cx = crate::window::app();
            cx.server().client().is_some_and(|client| client.keeps_tabs())
                && cx.server_workspaces().entry_of(&probe).is_some()
        },
        move |ok| {
            if !ok {
                return give_up(SCENARIO, "the server keeps the folder's tabs");
            }
            phone_opens(controller, root);
        },
    );
}

/// The iPhone's opening: a terminal tab of the workspace, which the window then shows.
fn phone_opens(controller: Retained<WindowController>, root: PathBuf) {
    let Some(workspace) = crate::window::app().server_workspaces().entry_of(&root) else {
        return give_up(SCENARIO, "the folder is a workspace of the server");
    };
    let opened = ask(move |client| {
        let opening = TabOpening::Terminal { spec: None };
        match client.open_tab("selftest-phone", &workspace.id, opening, Some("iPhone"), None, ASK) {
            ide_server::SessionOutcome::Answered(entry) => Some(entry),
            _ => None,
        }
    });
    let (probe, window) = (Arc::clone(&opened), controller.clone());
    wait_until(
        move || {
            taken(&probe)
                .flatten()
                .is_some_and(|entry| showing(&window, entry.terminal).is_some())
        },
        move |ok| {
            let entry = taken(&opened).flatten();
            check(
                "a tab the iPhone opens shows in the folder's window",
                ok,
                format!("{entry:?}"),
            );
            let Some(entry) = entry else {
                return give_up(SCENARIO, "the server opened the tab");
            };
            let bound = showing(&controller, entry.terminal)
                .and_then(|view| crate::window::app().server_tabs().tab_of(&Local::Terminal(view.id())));
            check(
                "the window knows it by the server's tab id",
                bound.as_deref() == Some(entry.id.as_str()),
                format!("{bound:?}"),
            );
            let title = showing(&controller, entry.terminal).map(|view| {
                let kept = crate::window::app().server_tabs().title_of(view.id());
                (crate::probe::tab_titles(&controller), view.title(), kept)
            });
            check(
                "its tab carries the server's title until the shell names it",
                title.as_ref().is_some_and(|(shown, named, kept)| {
                    let wanted = named.clone().unwrap_or_else(|| "iPhone".to_owned());
                    kept.as_deref() == Some("iPhone") && shown.contains(&wanted)
                }),
                format!("{title:?}"),
            );
            if let Some(window) = controller.window() {
                snapshot(&window, "server-tabs-opened");
            }
            mac_opens(controller, entry);
        },
    );
}

/// The Mac's opening: a terminal it opens runs as a tab of the server.
fn mac_opens(controller: Retained<WindowController>, phone: TabEntry) {
    let before: Vec<u64> = ide_ui_terminal::probe::state()
        .all()
        .iter()
        .map(|view| view.id())
        .collect();
    crate::terminal::open_tab(&controller, None);
    let fresh = move || {
        ide_ui_terminal::probe::state()
            .all()
            .into_iter()
            .find(|view| !before.contains(&view.id()))
    };
    let probe = fresh.clone();
    wait_until(
        move || {
            probe().is_some_and(|view| {
                crate::window::app()
                    .server_tabs()
                    .tab_of(&Local::Terminal(view.id()))
                    .is_some()
                    && view.joined().server.is_some()
            })
        },
        move |ok| {
            check("a terminal the Mac opens is a tab of the server", ok, "");
            let Some(view) = fresh() else {
                return give_up(SCENARIO, "the Mac's terminal is open");
            };
            reorders(controller, phone, view);
        },
    );
}

/// The server ordering the window's tabs anew, one way and back, leaves the tab in front where it is and the tab bar
/// showing the tabs as they are ordered, with no other of them on screen.
fn reorders(controller: Retained<WindowController>, phone: TabEntry, mine: Retained<TerminalView>) {
    let cx = crate::window::app();
    let tabs = showing(&controller, phone.terminal).and_then(|view| cx.terminals().tab_of(view.id()));
    let (Some(theirs), Some(ours)) = (tabs, cx.terminals().tab_of(mine.id())) else {
        return give_up(SCENARIO, "both terminals have a tab");
    };
    let back = controller.clone();
    reordered(controller, [ours, theirs], move || {
        let window = back.clone();
        reordered(back, [theirs, ours], move || phone_closes(window, phone, mine));
    });
}

/// Orders the tabs `ids` of `controller`'s window as the server does and checks the window after it.
fn reordered(controller: Retained<WindowController>, ids: [TabId; 2], then: impl FnOnce() + 'static) {
    let front = |controller: &WindowController| {
        let group = controller.window().and_then(|window| window.tabGroup());
        group.and_then(|group| group.selectedWindow())
    };
    let before = front(&controller);
    let taken = controller.tabs().put_in_order(&ids);
    let ordered: Vec<TabId> = (controller.tabs().ids().into_iter())
        .filter(|id| ids.contains(id))
        .collect();
    check(
        "the window takes the order the server gives its tabs",
        taken && ordered == ids,
        format!("{ordered:?}, wanted {ids:?}"),
    );
    let settled = |controller: &WindowController| {
        let titles = crate::probe::tab_titles(controller);
        let is_telling = titles.iter().collect::<std::collections::HashSet<_>>().len() == titles.len();
        is_telling
            && crate::probe::tab_bar_titles(controller) == titles
            && crate::probe::windows_on_screen(controller) == 1
    };
    let probe = controller.clone();
    wait_until(
        move || settled(&probe),
        move |ok| {
            check(
                "the tab bar shows the tabs in the server's order, one of them on screen",
                ok,
                format!(
                    "{:?} for {:?}, {} on screen",
                    crate::probe::tab_bar_titles(&controller),
                    crate::probe::tab_titles(&controller),
                    crate::probe::windows_on_screen(&controller)
                ),
            );
            let after = front(&controller);
            check(
                "the server ordering the window's tabs anew keeps the tab in front",
                before.is_some()
                    && before.as_deref().map(std::ptr::from_ref) == after.as_deref().map(std::ptr::from_ref),
                format!("{:?} → {:?}", before.map(|w| w.title()), after.map(|w| w.title())),
            );
            then();
        },
    );
}

/// The iPhone's closing: the window lets the tab go.
fn phone_closes(controller: Retained<WindowController>, phone: TabEntry, mine: Retained<TerminalView>) {
    let id = phone.id.clone();
    let _closed = ask(move |client| client.close_tab(&id, ASK).is_ok());
    let window = controller.clone();
    wait_until(
        move || showing(&window, phone.terminal).is_none(),
        move |ok| {
            check("a tab the iPhone closes leaves the window", ok, "");
            mac_closes(controller, mine);
        },
    );
}

/// The Mac's closing: the server's list lets the tab go.
fn mac_closes(controller: Retained<WindowController>, mine: Retained<TerminalView>) {
    let cx = crate::window::app();
    let Some(id) = cx.server_tabs().tab_of(&Local::Terminal(mine.id())) else {
        return give_up(SCENARIO, "the Mac's terminal is the server's tab");
    };
    if let Some(tab) = cx.terminals().tab_of(mine.id()) {
        controller.tabs().close_now(tab);
        check(
            "the tab stays open until its close is recorded",
            controller.tabs().ids().contains(&tab),
            "",
        );
    }
    let listed = move |id: String| {
        ask(move |client| {
            (client.tabs(None, ASK).unwrap_or_default().iter()).any(|list| list.tabs.iter().any(|tab| tab.id == id))
        })
    };
    let asked = Arc::new(Mutex::new(listed(id.clone())));
    wait_until(
        move || {
            let current = Arc::clone(&asked.lock_ignoring_poison());
            match taken(&current) {
                Some(false) => true,
                Some(true) => {
                    *asked.lock_ignoring_poison() = listed(id.clone());
                    false
                }
                None => false,
            }
        },
        move |ok| {
            check("a tab the Mac closes leaves the server's list", ok, "");
            let cx = crate::window::app();
            let id = cx.server_tabs().tab_of(&Local::Terminal(mine.id()));
            check("the closed tab is no longer bound", id.is_none(), format!("{id:?}"));
            locked::phone_opens();
        },
    );
}
