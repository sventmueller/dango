//! The tabs of remote workspaces, which the server on their machine keeps (docs/phase-30.md, E440, B14): the Mac
//! follows that server's list through its connection there (docs/phase-29.md, E425) as it follows its own server's,
//! in the workspace's window, opened behind the others where none shows it (R161). A terminal tab there runs as the
//! server's terminal, which the Mac joins by its id over ssh (`ide-server run --id`); the terminals the Mac opens there
//! itself stay its own, joined by a name of their own (E296).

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
    };
    cx.server_tabs().there.borrow_mut().insert(bin.clone(), there);
    crate::server_agents::with_host(cx, &bin.clone(), move |cx, client| {
        if client.is_some() {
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
/// window show its agent tabs.
pub(crate) fn follow_there(cx: &AppContext, bin: &Path) {
    let Some(workspace) = cx
        .server_tabs()
        .there
        .borrow()
        .get(bin)
        .map(|there| there.workspace.clone())
    else {
        return;
    };
    let Some(client) = crate::server_agents::host_client(cx, bin).filter(|client| client.keeps_tabs()) else {
        return;
    };
    let (back, folder, asked) = (cx.back(), bin.to_path_buf(), Arc::clone(&client));
    let then = crate::server_agents::on_main(move |list: Option<TabList>| {
        let Some(list) = list else {
            return;
        };
        back.with(|cx| shown_there(cx, &folder, &list, client));
    });
    crate::server_link::off_main(move || {
        then(asked.tabs(Some(&workspace), ASK).ok().and_then(|mut lists| lists.pop()));
    });
}

/// Makes the window of the remote workspace whose stand-ins are in `bin` show `list` of `client`'s server, unless a
/// start's answer is on the way; where none shows it and the list has tabs to open, one opens behind the others.
fn shown_there(cx: &Rc<AppContext>, bin: &Path, list: &TabList, client: Arc<Client>) {
    if cx.server_tabs().busy.get() > 0 {
        return;
    }
    let window = (cx.windows().all().into_iter()).find(|controller| {
        !controller.is_closed()
            && crate::window::remote_of(controller)
                .is_some_and(|remote| ide_remote::registry::bin_for(&remote.base).as_deref() == Some(bin))
    });
    apply::took_in(cx, Some(bin), &list.epoch, std::slice::from_ref(list));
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
            open_behind(cx, bin);
        }
        return;
    };
    let source = Source {
        client,
        bin: Some(bin.to_path_buf()),
    };
    apply::follow(cx, &controller, list, &source);
}

/// Opens the window of the remote workspace whose stand-ins are in `bin` behind the others without the focus, its
/// machine connecting, once, and reads its tabs again when it is there (R161).
fn open_behind(cx: &Rc<AppContext>, bin: &Path) {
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
        let controller = WindowController::open_hidden(cx, mtm, Some(base));
        controller.restore_layout();
        if let Some(window) = controller.window() {
            window.orderBack(None);
        }
    }
    cx.server_tabs().opening.borrow_mut().remove(&workspace);
    follow_there(cx, bin);
}
