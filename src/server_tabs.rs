//! The Mac follows the server's agent and terminal tabs (docs/phase-30.md, E437–E441): it opens them through the
//! server, which names each by its tab id; on connecting and after every change of a workspace's tabs it reads the
//! list off the main thread and makes its windows show it, a window of the folder opened behind the others where none
//! shows it (R161); it closes what the server closed, takes titles and order from it and sends its own, and registers
//! the tabs it opened without the server instead of losing them (R162). A tab in a folder the user does not trust
//! shows locked until they trust it (E441).

mod apply;
mod closes;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod terminals;
mod there;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_server::Client;
use ide_server_sessions::tabs::Bindings;
pub(crate) use ide_server_sessions::tabs::{Local, SERVED, TabStart, plan};
use ide_wire::{Event, TabEntry, TabList};

use crate::context::AppContext;
use crate::server_link::Connection;
use crate::window::WindowController;

pub(crate) use closes::{closing, keep_before};
use plan::Closing;
pub(crate) use terminals::{prepared, start as start_terminal, title_of, trust_changed};
pub(crate) use there::{began_there, follow_there, listed_there, tab_start_there};

/// How long the server may take to list, name, order, register or close tabs.
const ASK: Duration = Duration::from_secs(5);

/// What the Mac keeps of the server's tabs while it runs.
#[derive(Default)]
pub(crate) struct ServerTabs {
    bindings: Bindings,
    /// Opens and starts of tabs whose answers are on the way; a list read meanwhile may lack them.
    busy: Cell<usize>,
    /// A read is due once the one under way or the busy starts are over.
    due: Cell<bool>,
    reading: Cell<bool>,
    /// Counts the reads of the remote workspaces' lists.
    turns: Cell<u64>,
    /// The workspaces whose window opens behind the others now (R161).
    opening: RefCell<HashSet<String>>,
    /// Each remote workspace on its machine's server, by the stand-ins folder.
    there: RefCell<std::collections::HashMap<PathBuf, there::There>>,
    /// The terminal views whose tab's open or start is on the way.
    starting: RefCell<HashSet<u64>>,
    /// The server's terminal each view joins as it starts, as its tab answered.
    prepared: RefCell<std::collections::HashMap<u64, u64>>,
    /// The terminal views that wait for their folder to be trusted (E441).
    locked: RefCell<HashSet<u64>>,
    /// The terminal views whose open got no answer, which start again under the same key as the lists are read (F4).
    unanswered: RefCell<HashSet<u64>>,
    /// The restored terminal views whose terminal the server lost, as it does when it restarts with the Mac: they start
    /// once its list, which may keep their tab, was followed.
    lost: RefCell<HashSet<u64>>,
    /// The key under which each terminal view without a tab opens its terminal, until the server told what came of it.
    apart: RefCell<std::collections::HashMap<u64, String>>,
    /// Whether the closes kept on disk were read (C11).
    closes_loaded: Cell<bool>,
    /// A read of the close journal or its retry is on the way.
    closes_reading: Cell<bool>,
    /// The closes on their way to a server.
    closes_sending: RefCell<HashSet<Closing>>,
}

impl ServerTabs {
    pub(crate) fn bindings(&self) -> &Bindings {
        &self.bindings
    }

    /// The server's tab `local` shows.
    pub(crate) fn tab_of(&self, local: &Local) -> Option<String> {
        self.bindings.tab_of(local)
    }
}

/// The client of the app's server when it keeps the tabs.
fn keeping(cx: &AppContext) -> Option<Arc<Client>> {
    cx.server().client().filter(|client| client.keeps_tabs())
}

/// The app's server connected: the Mac follows its list from now on.
pub(crate) fn connected(cx: &AppContext) {
    cx.server_tabs().reading.set(false);
    read(cx);
}

/// Handles `event` if it is about the tabs, and says whether it was.
pub(crate) fn heard(cx: &AppContext, event: Option<&Event>) -> bool {
    match event {
        Some(Event::TabsChanged { .. }) => {
            read(cx);
            true
        }
        _ => false,
    }
}

/// Reads the server's tabs again and follows them, as after the Mac's windows changed, when what it renamed, moved or
/// opened goes to the server, or once the workspaces are known.
pub(crate) fn follow(cx: &AppContext) {
    read(cx);
}

/// Reads the tabs of the app's server and of every remote workspace's again, once a launch put every workspace back.
pub(crate) fn follow_all(cx: &AppContext) {
    follow(cx);
    let bins: Vec<PathBuf> = cx.server_tabs().there.borrow().keys().cloned().collect();
    for bin in bins {
        follow_there(cx, &bin);
    }
}

/// The tabs a server listed and its sessions right after, which say whether a tab's session sleeps (E453).
type Read<T> = (Option<T>, Option<Vec<ide_wire::SessionEntry>>);

/// Reads the lists off the main thread and follows them; a read while one runs, or while a start's answer is on the
/// way, waits for that.
fn read(cx: &AppContext) {
    let Some((client, connection)) = Connection::open(cx).filter(|(client, _)| client.keeps_tabs()) else {
        return;
    };
    if !closes::loaded(cx) {
        return;
    }
    let tabs = cx.server_tabs();
    if tabs.reading.get() || tabs.busy.get() > 0 {
        tabs.due.set(true);
        return;
    }
    tabs.reading.set(true);
    tabs.due.set(false);
    let epoch = tabs.bindings.epoch();
    let client_of = Arc::clone(&client);
    let then = crate::server_agents::on_main(move |(lists, sessions): Read<Vec<TabList>>| {
        connection.apply_now(|cx| {
            let tabs = cx.server_tabs();
            if let Some(sessions) = sessions {
                crate::server_agents::listed(&**cx, None, &sessions);
            }
            tabs.reading.set(false);
            match lists {
                Some(_) if tabs.bindings.epoch() != epoch || tabs.busy.get() > 0 => tabs.due.set(true),
                Some(lists) => apply::lists(cx, &client_of, &lists),
                None => {}
            }
            if tabs.due.get() {
                read(cx);
            }
        });
    });
    ide_core::thread::detach_answering(
        "server-tab-list",
        then,
        move |then| {
            then((
                client.tabs(None, ASK).ok(),
                client.session_list(ASK).ok().map(|list| list.sessions),
            ));
        },
        |then, error| {
            ide_core::diag::report("reading the server's tabs", error);
            then((None, None));
        },
    );
}

/// The open window of `folder`, also of one that is gone from the disk, which the window names but could not read.
fn window_of(cx: &AppContext, folder: &std::path::Path) -> Option<objc2::rc::Retained<WindowController>> {
    let lists = cx.server_workspaces();
    let folder = lists.resolved(folder);
    (cx.windows().all().into_iter()).find(|controller| {
        !controller.is_closed()
            && (controller.folder().project_root())
                .or_else(|| controller.folder().project())
                .is_some_and(|shown| lists.resolved(&shown) == folder)
    })
}

/// The Mac's tab that shows document `tab` of `controller`'s window.
pub(crate) fn local_of(controller: &WindowController, tab: ide_ui_common::workspace_host::TabId) -> Option<Local> {
    let agent = (ide_ui_agent::of_workspace(controller).into_iter()).find(|agent| agent.tab() == Some(tab));
    if let Some(agent) = agent {
        return Some(Local::Agent(agent.thread_id().to_string()));
    }
    crate::terminal::of_document(controller, tab).map(|view| Local::Terminal(view.id()))
}

/// How the agent tab of thread `thread` starts its session of `agent` in `folder`: as the server's tab it shows, as a
/// new tab of the server's workspace of the folder, or, where the server keeps no tabs or not this agent's, as before.
pub(crate) fn tab_start(
    cx: &AppContext,
    thread: Option<&str>,
    agent: &str,
    folder: &std::path::Path,
) -> Option<TabStart> {
    keeping(cx)?;
    let agent = SERVED.into_iter().find(|served| *served == agent)?;
    if let Some(id) = thread.and_then(|thread| cx.server_tabs().tab_of(&Local::Agent(thread.to_owned()))) {
        return Some(TabStart::Kept(id));
    }
    let lists = cx.server_workspaces();
    let entry = lists.entry_of(folder).filter(|_| lists.is_live())?;
    Some(TabStart::Open {
        workspace: entry.id,
        agent,
    })
}

/// A start of a tab goes to the server; lists read until its answer came are read again.
pub(crate) fn begin(cx: &AppContext) {
    let tabs = cx.server_tabs();
    tabs.busy.set(tabs.busy.get() + 1);
}

/// The start [`begin`] noted answered with `entry`, which the agent tab of `thread` shows from now on.
pub(crate) fn began(cx: &AppContext, thread: Option<String>, entry: Option<&TabEntry>) {
    let tabs = cx.server_tabs();
    tabs.busy.set(tabs.busy.get().saturating_sub(1));
    if let (Some(thread), Some(entry)) = (thread, entry) {
        tabs.bindings.bind(&entry.id, Local::Agent(thread), Some(&entry.title));
    }
    if tabs.busy.get() > 0 {
        return;
    }
    if tabs.due.get() {
        read(cx);
    }
    there::read_due(cx);
}

/// A workspace whose window opens behind the others; once that is there or given up, its tabs are read again.
struct Opening {
    back: crate::leitstand::Back,
    workspace: String,
    /// The stand-ins folder of a remote workspace, whose tabs its machine's server keeps.
    bin: Option<PathBuf>,
}

impl Opening {
    /// Notes that the window of `workspace` opens; `None` while it does already.
    fn begin(cx: &AppContext, workspace: &str, bin: Option<PathBuf>) -> Option<Opening> {
        let new = cx.server_tabs().opening.borrow_mut().insert(workspace.to_owned());
        new.then(|| Opening {
            back: cx.back(),
            workspace: workspace.to_owned(),
            bin,
        })
    }

    fn end(&self, cx: &AppContext) {
        cx.server_tabs().opening.borrow_mut().remove(&self.workspace);
        match &self.bin {
            Some(bin) => follow_there(cx, bin),
            None => read(cx),
        }
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.back.with(|cx| self.end(cx));
    }
}

/// Opens a window of `folder` with the tabs `fill` opens behind the others without the focus, once per workspace, and
/// reads the lists again when it is there (R161).
fn open_behind(cx: &Rc<AppContext>, workspace: &str, folder: PathBuf, fill: impl FnOnce(&WindowController) + 'static) {
    let Some(opening) = Opening::begin(cx, workspace, None) else {
        return;
    };
    let Some(mtm) = ide_core::main_thread::marker() else {
        return;
    };
    crate::window::workspaces::open_behind(cx, mtm, folder, move |controller| {
        fill(controller);
        drop(opening);
    });
}
