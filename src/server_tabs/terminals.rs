//! The terminals of workspaces whose tabs the app's server keeps (docs/phase-30.md, E439, E441): a view starts as the
//! server's tab it shows, or as a new one of its workspace, asked off the main thread under a key made before, and its
//! shell starts once the server answered with the terminal; until then the view shows that it starts. One in a folder
//! the user does not trust shows locked and starts as its tab once they trust it. A terminal tab of a remote
//! workspace's server starts there and the view joins its terminal by id over ssh (E440).

use ide_ui_terminal::{TerminalView, find};
use ide_wire::TabEntry;

use super::flow::{Came, CameApart, Start, Starts, came, came_apart, is_open};
use super::{Local, closes::close_kept, keeping};
use crate::window::AppContext;
use ide_session::LaunchError;

use crate::server_agents::{Answered, Joined, TerminalAsk};

/// Starts the shell of `view` with `env` through the server's tab where the server keeps the tabs of its workspace;
/// whether it does, `false` leaving it to start as before.
pub(crate) fn start(cx: &AppContext, view: &TerminalView, env: &[(String, String)]) -> bool {
    if view.joined().remote.is_some() {
        return false;
    }
    let id = view.id();
    let tabs = cx.server_tabs();
    let tab = tabs.tab_of(&Local::Terminal(id));
    let client = keeping(cx);
    let starts = Starts {
        waits: tabs.starting.borrow().contains(&id) || tabs.lost.borrow().contains(&id),
        host: tab.as_ref().and_then(|tab| tabs.bindings.host_of(tab)),
        tab,
        keeps: client.is_some(),
        apart: ide_ui_terminal::rejoins(view).is_some() || tabs.apart.borrow().contains_key(&id),
        listed: (cx.windows().get(view.window_id().get()))
            .and_then(|controller| crate::window::workspaces::listed_entry(&controller))
            .map(|entry| entry.id),
    };
    let ask = match starts.how() {
        Start::Waits => return true,
        Start::There(tab, bin) => {
            start_there(cx, id, env, tab, &bin);
            return true;
        }
        Start::Apart { opens } => return start_apart(cx, view, env, opens),
        Start::Tab(tab) => TerminalAsk::Start(tab),
        Start::New(workspace) => TerminalAsk::Open(
            workspace,
            ide_servers::terminals::spec(&ide_ui_terminal::spawn_options(view), env),
        ),
    };
    let Some(client) = client else { return false };
    let opens = matches!(ask, TerminalAsk::Open(..));
    let back = cx.back();
    let env = env.to_vec();
    let then = crate::server_agents::on_main(move |answered: Answered| {
        back.with(|cx| answered_with(cx, id, opens, &env, answered));
    });
    let key = match opens {
        true => tabs.bindings.open_key(&Local::Terminal(id)),
        false => format!("terminal-{}", ide_thread::ThreadId::new()),
    };
    if !crate::server_agents::terminal_tab(client, ask, key, then) {
        ide_core::diag::report("server", "no thread could start a terminal tab in the server");
        return false;
    }
    tabs.starting.borrow_mut().insert(id);
    super::begin(cx);
    crate::terminal::show_starting(cx, id);
    true
}

/// Starts the shell of `view` with `env` in the app's server without a tab of its list: in the terminal it showed while
/// that runs, else in a new one, or with `opens` false once the server's list was followed; whether it does, `false`
/// without a server.
fn start_apart(cx: &AppContext, view: &TerminalView, env: &[(String, String)], opens: bool) -> bool {
    let Some(client) = cx.server().client() else {
        return false;
    };
    let (id, tabs) = (view.id(), cx.server_tabs());
    let key = (tabs.apart.borrow_mut().entry(id))
        .or_insert_with(|| format!("terminal-{}", ide_thread::ThreadId::new()))
        .clone();
    let spec = opens.then(|| ide_servers::terminals::spec(&ide_ui_terminal::spawn_options(view), env));
    let back = cx.back();
    let env = env.to_vec();
    let then = crate::server_agents::on_main(move |joined: Joined| {
        back.with(|cx| joined_apart(cx, id, &env, joined));
    });
    if !crate::server_agents::terminal_apart(client, ide_ui_terminal::rejoins(view), spec, key, then) {
        ide_core::diag::report("server", "no thread could start a terminal in the server");
        tabs.apart.borrow_mut().remove(&id);
        return false;
    }
    tabs.starting.borrow_mut().insert(id);
    super::begin(cx);
    crate::terminal::show_starting(cx, id);
    true
}

/// The server answered view `id`, which starts without a tab: its shell runs here only where none can run there.
fn joined_apart(cx: &AppContext, id: u64, env: &[(String, String)], joined: Joined) {
    let tabs = cx.server_tabs();
    tabs.starting.borrow_mut().remove(&id);
    super::began(cx, None, None);
    let Some(view) = find(id) else {
        tabs.apart.borrow_mut().remove(&id);
        if let Ok(Some((terminal, _))) = joined
            && !cx.session().is_quitting()
        {
            crate::server_terminal::close(cx, terminal);
        }
        return;
    };
    let came = came_apart(&joined, || distrusted(cx, &view));
    if came == CameApart::Unanswered {
        return no_answer(cx, &view);
    }
    tabs.apart.borrow_mut().remove(&id);
    match came {
        CameApart::Locked => return lock(cx, id),
        CameApart::Lost => {
            tabs.lost.borrow_mut().insert(id);
            ide_ui_terminal::lost_terminal(&view);
            return super::follow(cx);
        }
        CameApart::Runs(terminal, pid) => {
            cx.server().fronts().started(terminal, pid);
            tabs.prepared.borrow_mut().insert(id, terminal);
        }
        CameApart::Here | CameApart::Unanswered => {}
    }
    tabs.locked.borrow_mut().remove(&id);
    crate::terminal::show_started(cx, id);
    view.spawn(env);
    crate::window::record::changed();
}

/// The server may run the shell of `view`, so none starts here: the view says so and asks again under its key as the
/// lists are read.
fn no_answer(cx: &AppContext, view: &TerminalView) {
    cx.server_tabs().unanswered.borrow_mut().insert(view.id());
    view.notify(&splat_i18n::tf(
        "Das Terminal konnte nicht starten: {}",
        &[splat_i18n::t("Der Server antwortet nicht.")],
    ));
}

/// The server answered the start of view `id`'s terminal, which `opens` a new tab: the shell starts as the tab's
/// terminal, the view shows locked where the folder is not trusted, and starts as before where the server did not take
/// it. Where its answer did not come the server may have opened the tab, so no shell starts here: the view asks again
/// under the same key as the lists are read, or binds to the tab the list shows under it (F4).
fn answered_with(cx: &AppContext, id: u64, opens: bool, env: &[(String, String)], answered: Answered) {
    let tabs = cx.server_tabs();
    tabs.starting.borrow_mut().remove(&id);
    let local = Local::Terminal(id);
    if !matches!(answered, Err(why) if is_open(why)) {
        tabs.bindings.kept_mut().keys.remove(&local);
    }
    let entry = match &answered {
        Ok(Ok(entry)) => Some(entry),
        _ => None,
    };
    if let Some(entry) = entry.filter(|_| opens) {
        tabs.bindings.bind(&entry.id, local.clone(), None);
    }
    super::began(cx, None, None);
    let Some(view) = find(id) else {
        close_kept(cx, &local);
        return;
    };
    match came(&answered, || trusted(cx, &view)) {
        Came::Runs(terminal) => {
            tabs.prepared.borrow_mut().insert(id, terminal);
            tabs.locked.borrow_mut().remove(&id);
            crate::terminal::show_started(cx, id);
            view.spawn(env);
            crate::window::record::changed();
        }
        Came::Locked => lock(cx, id),
        Came::Unanswered => no_answer(cx, &view),
        Came::Apart => {
            if !start_apart(cx, &view, env, true) {
                crate::terminal::show_started(cx, id);
                view.spawn(env);
            }
        }
    }
}

/// Starts the server's tab `tab` of the machine whose stand-ins are in `bin`, which view `id` shows, and joins the view
/// to its terminal there with `env`.
fn start_there(cx: &AppContext, id: u64, env: &[(String, String)], tab: String, bin: &std::path::Path) {
    cx.server_tabs().starting.borrow_mut().insert(id);
    crate::terminal::show_starting(cx, id);
    let env = env.to_vec();
    crate::server_agents::with_host(cx, bin, move |cx, client| {
        let client = match client {
            Ok(client) => client,
            Err(Some(why)) => return answered_there(cx, id, &env, Ok(Err(LaunchError::Start(why.0)))),
            Err(None) => return answered_there(cx, id, &env, Err(ide_ui_agent::Unreached::Unreachable)),
        };
        let back = cx.back();
        let heard = env.clone();
        let then = crate::server_agents::on_main(move |answered: Answered| {
            back.with(|cx| answered_there(cx, id, &heard, answered));
        });
        let key = format!("terminal-{}", ide_thread::ThreadId::new());
        if !crate::server_agents::terminal_tab(client, TerminalAsk::Start(tab), key, then) {
            ide_core::diag::report("server", "no thread could start a terminal tab in a remote server");
            answered_there(cx, id, &env, Err(ide_ui_agent::Unreached::Unreachable));
        }
    });
}

/// The remote server answered the start of view `id`'s tab: the view joins its terminal there, shows locked where
/// programs may not run there, or says why it did not start.
fn answered_there(cx: &AppContext, id: u64, env: &[(String, String)], answered: Answered) {
    cx.server_tabs().starting.borrow_mut().remove(&id);
    let Some(view) = find(id) else {
        return;
    };
    let remote =
        (cx.windows().get(view.window_id().get())).and_then(|controller| crate::window::remote_of(&controller));
    let Some(remote) = remote else {
        return;
    };
    let why = match answered {
        Ok(Ok(TabEntry {
            terminal: Some(terminal),
            ..
        })) => {
            cx.server_tabs().locked.borrow_mut().remove(&id);
            crate::terminal::show_started(cx, id);
            view.set_program(crate::remote::attach_program(&remote, terminal));
            view.spawn(env);
            return;
        }
        // Also where this Mac may run programs there, as the trust can be taken back on an iPhone.
        Ok(Ok(_) | Err(LaunchError::Untrusted(_))) => return lock(cx, id),
        Ok(Err(_)) if !remote.runs_there() => return lock(cx, id),
        Ok(Err(LaunchError::Start(why))) => why,
        Ok(Err(why)) => why.to_string(),
        Err(ide_ui_agent::Unreached::Unreachable) => splat_i18n::t("Der Server ist nicht erreichbar.").to_owned(),
        Err(ide_ui_agent::Unreached::Mismatch | ide_ui_agent::Unreached::Unsupported) => ide_ui_agent::mismatch().0,
        Err(_) => splat_i18n::t("Der Server antwortet nicht.").to_owned(),
    };
    crate::terminal::show_started(cx, id);
    view.notify(&splat_i18n::tf("Das Terminal konnte nicht starten: {}", &[&why]));
}

/// Whether the folder of `view`'s window is one the user trusts.
fn trusted(cx: &AppContext, view: &TerminalView) -> bool {
    let root = cx
        .windows()
        .get(view.window_id().get())
        .and_then(|c| c.folder().project_root());
    root.is_some_and(|root| crate::trust::is_trusted(cx, &root))
}

/// Whether the folder of `view`'s window is one the user does not trust; a window without a folder has none.
fn distrusted(cx: &AppContext, view: &TerminalView) -> bool {
    let controller = cx.windows().get(view.window_id().get());
    (controller.and_then(|c| c.folder().project_root())).is_some_and(|root| !crate::trust::is_trusted(cx, &root))
}

/// Shows view `id` locked until its folder is trusted (E441).
fn lock(cx: &AppContext, id: u64) {
    cx.server_tabs().locked.borrow_mut().insert(id);
    crate::terminal::show_locked(cx, id);
}

/// The user trusts `root` now: the locked terminals of its windows start as their tabs.
pub(crate) fn trust_changed(cx: &AppContext, root: &std::path::Path) {
    let locked: Vec<u64> = cx.server_tabs().locked.borrow().iter().copied().collect();
    for id in locked {
        let Some(view) = find(id) else {
            cx.server_tabs().locked.borrow_mut().remove(&id);
            continue;
        };
        let shows = (cx.windows().get(view.window_id().get()))
            .and_then(|controller| controller.folder().project_root())
            .is_some_and(|shown| shown == root);
        if shows {
            crate::terminal::wake(cx, &view);
        }
    }
}
