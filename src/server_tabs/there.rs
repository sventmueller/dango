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
use ide_wire::{TabEntry, TabList};

use super::apply::{self, Source};
use super::plan::{self, Step};
use super::{ASK, Local, SERVED, TabStart};
use crate::context::AppContext;
use crate::window::WindowController;

/// A remote workspace on its machine's server.
pub(super) struct There {
    /// Its id there.
    workspace: String,
    /// The machine, for a window opened behind the others.
    target: Target,
    /// Its copy on this Mac.
    base: PathBuf,
    reads: RefCell<Reads>,
}

/// The reads of one remote workspace's list, one at a time, so an older list never follows a newer one.
#[derive(Debug, Default)]
struct Reads {
    /// The read on its way, with the bindings' [`super::ServerTabs::epoch`] as it went out.
    under_way: Option<(u64, u64)>,
    /// Another is due once that one, or the starts whose answers are on the way, are over.
    is_due: bool,
}

/// What becomes of a list that came.
#[derive(Debug, PartialEq, Eq)]
enum Came {
    /// It is the newest.
    Follow,
    /// Tabs were bound or started since it was asked for, so it is read again.
    Again,
    /// It belongs to a read nobody waits for any more.
    Late,
}

impl Reads {
    /// Starts the read `turn` at the bindings' `epoch`; `false` while it has to wait.
    fn begin(&mut self, turn: u64, epoch: u64, is_busy: bool) -> bool {
        self.is_due = is_busy || self.under_way.is_some();
        if !self.is_due {
            self.under_way = Some((turn, epoch));
        }
        !self.is_due
    }

    fn end(&mut self, turn: u64, epoch: u64, is_busy: bool) -> Came {
        match self.under_way {
            Some((waited, asked_at)) if waited == turn => {
                self.under_way = None;
                if asked_at == epoch && !is_busy {
                    return Came::Follow;
                }
                self.is_due = true;
                Came::Again
            }
            _ => Came::Late,
        }
    }
}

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
    Some(TabStart::Open { workspace, agent })
}

/// [`super::began`] for a start in the server of the machine whose stand-ins are in `bin`.
pub(crate) fn began_there(cx: &AppContext, bin: &Path, thread: Option<String>, entry: Option<&TabEntry>) {
    if let Some(entry) = entry {
        cx.server_tabs().hosted(&entry.id, Some(bin));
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
        if !(there.reads.borrow_mut()).begin(turn, tabs.epoch.get(), tabs.busy.get() > 0) {
            return;
        }
        there.workspace.clone()
    };
    tabs.turns.set(turn);
    let (back, folder, asked) = (cx.back(), bin.to_path_buf(), Arc::clone(&client));
    let then = crate::server_agents::on_main(move |(list, sessions): super::Read<TabList>| {
        back.with(|cx| {
            let current = crate::server_agents::host_client(cx, &folder).is_some_and(|now| Arc::ptr_eq(&now, &client));
            if let Some(sessions) = sessions.filter(|_| current) {
                crate::server_agents::listed(cx, Some(&folder), &sessions);
            }
            let tabs = cx.server_tabs();
            let came = (tabs.there.borrow().get(&folder)).map_or(Came::Late, |there| {
                (there.reads.borrow_mut()).end(turn, tabs.epoch.get(), tabs.busy.get() > 0)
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
        .filter(|(_, there)| {
            let mut reads = there.reads.borrow_mut();
            reads.under_way.is_none() && std::mem::take(&mut reads.is_due)
        })
        .map(|(bin, _)| bin.clone())
        .collect();
    for bin in due {
        follow_there(cx, &bin);
    }
}

/// Makes the window of the remote workspace whose stand-ins are in `bin` show `list` of `client`'s server; where none shows it and the list has tabs to open, one opens behind the others.
fn shown_there(cx: &Rc<AppContext>, bin: &Path, list: &TabList, client: Arc<Client>) {
    let window = (cx.windows().all().into_iter()).find(|controller| {
        !controller.is_closed()
            && crate::window::remote_of(controller)
                .is_some_and(|remote| ide_remote::registry::bin_for(&remote.base).as_deref() == Some(bin))
    });
    apply::took_in(cx, Some(bin), &list.epoch, std::slice::from_ref(list));
    let source = Source {
        client,
        bin: Some(bin.to_path_buf()),
    };
    let Some(controller) = window else {
        let base = cx.server_tabs().there.borrow().get(bin).map(|there| there.base.clone());
        if base.is_some_and(|base| cx.workspaces().is_coming(&base)) {
            return;
        }
        let mut kept = cx.server_tabs().kept.borrow().clone();
        if plan::plan(list, Some(bin), &[], &mut kept)
            .iter()
            .any(|step| matches!(step, Step::Open(_)))
        {
            open_behind(cx, bin, |controller| apply::follow(cx, controller, list, &source));
        }
        return;
    };
    apply::follow(cx, &controller, list, &source);
}

/// Opens the window of the remote workspace whose stand-ins are in `bin` with the tabs `fill` opens behind the others
/// without the focus, its machine connecting, once, and reads its tabs again when it is there (R161).
fn open_behind(cx: &Rc<AppContext>, bin: &Path, fill: impl FnOnce(&WindowController)) {
    let Some((target, base, workspace)) = (cx.server_tabs().there.borrow().get(bin))
        .map(|there| (there.target.clone(), there.base.clone(), there.workspace.clone()))
    else {
        return;
    };
    if !cx.server_tabs().opening.borrow_mut().insert(workspace.clone()) {
        return;
    }
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        let remote = cx.remotes().at(target, base.clone());
        remote.connect();
        crate::window::workspaces::open_behind(cx, mtm, base, fill);
    }
    cx.server_tabs().opening.borrow_mut().remove(&workspace);
    follow_there(cx, bin);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_asked_for_before_a_newer_one_is_never_followed_after_it() {
        let mut reads = Reads::default();
        assert!(reads.begin(1, 5, false));
        assert!(!reads.begin(2, 5, false), "one at a time");
        assert!(reads.is_due, "and the other after it");
        assert_eq!(reads.end(1, 5, false), Came::Follow);
        assert!(reads.begin(3, 5, false));
        assert_eq!(reads.end(1, 5, false), Came::Late);
        assert_eq!(reads.end(3, 6, false), Came::Again, "a tab was bound since");
        assert!(reads.is_due);
    }

    #[test]
    fn a_list_waits_for_the_starts_whose_answers_are_on_the_way() {
        let mut reads = Reads::default();
        assert!(!reads.begin(1, 5, true));
        assert!(reads.is_due && reads.under_way.is_none());
        assert!(reads.begin(2, 5, false));
        assert_eq!(reads.end(2, 5, true), Came::Again);
    }

    #[test]
    fn a_read_for_a_workspace_listed_anew_is_late() {
        let mut anew = Reads::default();
        assert_eq!(anew.end(1, 5, false), Came::Late);
    }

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
        let (dir, hub, client) = crate::server_agents::tests::served(name);
        let cx = Rc::new(AppContext::default());
        cx.server_tabs().closes_loaded.set(true);
        cx.leitstand_runtime().unbind();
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
        crate::server_agents::connected_in_test(&cx, Path::new(BIN), Arc::clone(&client));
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
        }
    }

    fn is_reading(cx: &AppContext) -> bool {
        cx.server_tabs().there.borrow()[Path::new(BIN)]
            .reads
            .borrow()
            .under_way
            .is_some()
    }

    #[test]
    fn a_tab_starts_as_a_new_one_there_until_the_machine_answered_with_its_own() {
        let (_dir, _hub, client, cx) = following("there-starts");
        let bin = Path::new(BIN);
        let start = |thread, agent| tab_start_there(&cx, &client, bin, thread, agent);
        let opens = TabStart::Open {
            workspace: "w1".into(),
            agent: SERVED[0],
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
