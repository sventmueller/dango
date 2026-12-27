//! The tabs of remote workspaces, which the server on their machine keeps (docs/phase-30.md, E440, B14): the Mac
//! follows that server's list through its connection there (docs/phase-29.md, E425) as it follows its own server's,
//! in the workspace's window, opened behind the others where none shows it (R161). A terminal tab there runs as the
//! server's terminal, which the Mac joins by its id over ssh (`ide-server run --id`); the terminals the Mac opens there
//! itself stay its own, joined by a name of their own (E296).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ide_remote::Target;
use ide_server::Client;
use ide_server_sessions::tabs::Came;
use ide_wire::{TabEntry, TabList};

use super::apply::{self, Source};
use super::plan::{self, Step};
use super::{ASK, Local, Opening, SERVED, TabStart};
use crate::state::servers::There;
use crate::window::AppContext;
use crate::window::WindowController;

/// The remote workspace on `target` whose copy is `base` is workspace `workspace` on its machine's server: the Mac
/// follows its tabs there from now on.
pub(crate) fn listed_there(cx: &AppContext, base: &Path, target: Target, workspace: String) {
    let Some(bin) = ide_remote::registry::bin_for(base) else {
        return;
    };
    let there = There {
        workspace,
        target,
        base: base.to_path_buf(),
        reads: RefCell::default(),
    };
    cx.server_tabs().there.borrow_mut().insert(bin.clone(), there);
    crate::server_agents::with_host(cx, &bin.clone(), move |cx, client| {
        if client.is_ok() {
            follow_there(cx, &bin);
        }
    });
}

/// How the agent tab of thread `thread` starts its session of `agent` in the server `client` of the machine whose
/// stand-ins are in `bin` reaches: as the tab there it shows, or as a new tab of its workspace there.
pub(crate) fn tab_start_there(
    cx: &AppContext,
    client: &Client,
    bin: &Path,
    thread: Option<&str>,
    agent: &str,
) -> Option<TabStart> {
    if !client.keeps_tabs() {
        return None;
    }
    let agent = SERVED.into_iter().find(|served| *served == agent)?;
    let tabs = cx.server_tabs();
    if let Some(id) = thread.and_then(|thread| tabs.tab_of(&Local::Agent(thread.to_owned()))) {
        return Some(TabStart::Kept(id));
    }
    let workspace = tabs.there.borrow().get(bin)?.workspace.clone();
    Some(TabStart::Open {
        workspace,
        agent,
        title: super::title_of(cx, thread),
    })
}

/// [`super::began`] for a start in the server of the machine whose stand-ins are in `bin`.
pub(crate) fn began_there(cx: &AppContext, bin: &Path, thread: Option<String>, entry: Option<&TabEntry>) {
    if let Some(entry) = entry {
        cx.server_tabs().bindings.hosted(&entry.id, Some(bin));
    }
    super::began(cx, thread, entry);
}

/// Reads the tabs of the remote workspace on the machine whose stand-ins are in `bin` off the main thread and makes its
/// window show its agent tabs; a read while one runs, or while a start's answer is on the way, waits for that.
pub(crate) fn follow_there(cx: &AppContext, bin: &Path) {
    let Some(client) = crate::server_agents::host_client(cx, bin).filter(|client| client.keeps_tabs()) else {
        return;
    };
    if !super::closes::loaded(cx) {
        return;
    }
    let tabs = cx.server_tabs();
    let turn = tabs.turns.get() + 1;
    let workspace = {
        let there = tabs.there.borrow();
        let Some(there) = there.get(bin) else { return };
        if !(there.reads.borrow_mut()).begin(turn, tabs.bindings.epoch(), tabs.busy.get() > 0) {
            return;
        }
        there.workspace.clone()
    };
    tabs.turns.set(turn);
    let (back, folder, asked) = (cx.back(), bin.to_path_buf(), Arc::clone(&client));
    let then = crate::server_agents::on_main(move |(list, sessions): super::Read<TabList>| {
        back.with(|cx| {
            let current =
                crate::server_agents::host_client(&**cx, &folder).is_some_and(|now| Arc::ptr_eq(&now, &client));
            if let Some(sessions) = sessions.filter(|_| current) {
                crate::server_agents::listed(&**cx, Some(&folder), &sessions);
            }
            let tabs = cx.server_tabs();
            let came = (tabs.there.borrow().get(&folder)).map_or(Came::Late, |there| {
                (there.reads.borrow_mut()).end(turn, tabs.bindings.epoch(), tabs.busy.get() > 0)
            });
            if let Some(list) = list.filter(|_| came == Came::Follow && current) {
                shown_there(cx, &folder, &list, client);
            }
            if came == Came::Follow && !current {
                follow_there(cx, &folder);
            }
            read_due(cx);
        });
    });
    ide_core::thread::detach_answering(
        "remote-server-tab-list",
        then,
        move |then| {
            let list = asked.tabs(Some(&workspace), ASK).ok().and_then(|mut lists| lists.pop());
            then((list, asked.session_list(ASK).ok().map(|list| list.sessions)));
        },
        |then, error| {
            ide_core::diag::report("reading a remote server's tabs", error);
            then((None, None));
        },
    );
}

/// Reads the lists that became due while a read or a start was under way.
pub(super) fn read_due(cx: &AppContext) {
    if cx.server_tabs().busy.get() > 0 {
        return;
    }
    let due: Vec<PathBuf> = (cx.server_tabs().there.borrow().iter())
        .filter(|(_, there)| there.reads.borrow_mut().take_due())
        .map(|(bin, _)| bin.clone())
        .collect();
    for bin in due {
        follow_there(cx, &bin);
    }
}

/// The open window of the remote workspace whose stand-ins are in `bin`.
fn window_there(cx: &AppContext, bin: &Path) -> Option<objc2::rc::Retained<WindowController>> {
    (cx.windows().all().into_iter()).find(|controller| {
        !controller.is_closed()
            && crate::window::remote_of(controller)
                .is_some_and(|remote| ide_remote::registry::bin_for(&remote.base).as_deref() == Some(bin))
    })
}

/// Whether an open window follows the tabs of the remote workspace whose stand-ins are in `bin`.
pub(crate) fn follows_there(cx: &AppContext, bin: &Path) -> bool {
    cx.server_tabs().there.borrow().contains_key(bin) && window_there(cx, bin).is_some()
}

/// Makes the window of the remote workspace whose stand-ins are in `bin` show `list` of `client`'s server; where none shows it and the list has tabs to open, one opens behind the others.
fn shown_there(cx: &Rc<AppContext>, bin: &Path, list: &TabList, client: Arc<Client>) {
    let window = window_there(cx, bin);
    apply::took_in(cx, Some(bin), &list.epoch, std::slice::from_ref(list));
    let source = Source {
        client,
        bin: Some(bin.to_path_buf()),
    };
    let Some(controller) = window else {
        let base = cx.server_tabs().there.borrow().get(bin).map(|there| there.base.clone());
        if base.is_some_and(|base| cx.workspaces().is_coming(cx.server_workspaces(), &base)) {
            return;
        }
        let mut kept = cx.server_tabs().bindings.kept().clone();
        if plan::plan(list, Some(bin), &[], &mut kept)
            .iter()
            .any(|step| matches!(step, Step::Open(_)))
        {
            let list = list.clone();
            open_behind(cx, bin, move |controller| {
                apply::follow(controller.context(), controller, &list, &source);
            });
        }
        return;
    };
    apply::follow(cx, &controller, list, &source);
}

/// Opens the window of the remote workspace whose stand-ins are in `bin` with the tabs `fill` opens behind the others
/// without the focus, its machine connecting, once, and reads its tabs again when it is there.
fn open_behind(cx: &Rc<AppContext>, bin: &Path, fill: impl FnOnce(&WindowController) + 'static) {
    let Some((target, base, workspace)) = (cx.server_tabs().there.borrow().get(bin))
        .map(|there| (there.target.clone(), there.base.clone(), there.workspace.clone()))
    else {
        return;
    };
    let Some(opening) = Opening::begin(cx, &workspace, Some(bin.to_path_buf())) else {
        return;
    };
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return opening.end(cx);
    };
    let remote = cx.remotes().at(target, base.clone());
    remote.connect();
    crate::window::workspaces::open_behind(cx, mtm, base, move |controller| {
        fill(controller);
        drop(opening);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIN: &str = "/bin-there";

    /// The app with the remote workspace `w1` on a served machine, whose connection is open.
    fn following(
        name: &str,
    ) -> (
        ide_core::testing::Scratch,
        Arc<ide_server::Hub>,
        Arc<Client>,
        Rc<AppContext>,
    ) {
        let (dir, hub, client) = ide_server_sessions::testing::served(name);
        let cx = Rc::new(AppContext::default());
        cx.server_tabs().closes_loaded.set(true);
        cx.unbind();
        let target = Target {
            host: "server.invalid".into(),
            port: None,
            user: None,
            folder: "/srv/app".into(),
        };
        let there = There {
            workspace: "w1".into(),
            target,
            base: dir.path().join("copy"),
            reads: RefCell::default(),
        };
        (cx.server_tabs().there.borrow_mut()).insert(BIN.into(), there);
        ide_server_sessions::testing::connected_in_test(&*cx, Path::new(BIN), Arc::clone(&client));
        (dir, hub, client, cx)
    }

    fn entry() -> TabEntry {
        TabEntry {
            id: "t1".into(),
            kind: ide_wire::TabKind::Agent,
            title: "Claude".into(),
            agent: Some("claude".into()),
            conversation: None,
            session: None,
            terminal: None,
            trusted: true,
            once: None,
            led: false,
        }
    }

    fn is_reading(cx: &AppContext) -> bool {
        cx.server_tabs().there.borrow()[Path::new(BIN)]
            .reads
            .borrow()
            .is_under_way()
    }

    #[test]
    fn a_tab_starts_as_a_new_one_there_until_the_machine_answered_with_its_own() {
        let (_dir, _hub, client, cx) = following("there-starts");
        let bin = Path::new(BIN);
        let start = |thread, agent| tab_start_there(&cx, &client, bin, thread, agent);
        let opens = TabStart::Open {
            workspace: "w1".into(),
            agent: SERVED[0],
            title: None,
        };
        assert_eq!(start(Some("thread-1"), SERVED[0]), Some(opens));
        assert_eq!(start(None, "unknown"), None, "the server runs no such agent");
        super::super::begin(&cx);
        follow_there(&cx, bin);
        assert!(!is_reading(&cx), "a list waits for the start's answer");
        began_there(&cx, bin, Some("thread-1".into()), Some(&entry()));
        assert_eq!(start(Some("thread-1"), SERVED[0]), Some(TabStart::Kept("t1".into())));
        assert!(is_reading(&cx), "and is read once it came");
    }

    #[test]
    fn a_workspace_without_a_window_opens_one_only_for_tabs_to_show() {
        let (_dir, _hub, client, cx) = following("there-opens");
        let bin = Path::new(BIN);
        let mut list = TabList {
            workspace: "w1".into(),
            ..TabList::default()
        };
        shown_there(&cx, bin, &list, Arc::clone(&client));
        assert!(!is_reading(&cx), "nothing to show");
        list.tabs.push(entry());
        shown_there(&cx, bin, &list, Arc::clone(&client));
        assert!(is_reading(&cx), "read again once its window opened");
        assert!(cx.server_tabs().opening.borrow().is_empty());
        shown_there(&cx, Path::new("/elsewhere"), &list, client);
    }
}
