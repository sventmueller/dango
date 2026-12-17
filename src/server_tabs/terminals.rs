//! The terminals of workspaces whose tabs the app's server keeps (docs/phase-30.md, E439, E441): a view starts as the
//! server's tab it shows, or as a new one of its workspace, asked off the main thread under a key made before, and its
//! shell starts once the server answered with the terminal; until then the view shows that it starts. One in a folder
//! the user does not trust shows locked and starts as its tab once they trust it. A terminal tab of a remote
//! workspace's server starts there and the view joins its terminal by id over ssh (E440).

use ide_ui_terminal::{TerminalView, find};
use ide_wire::TabEntry;

use super::{Local, close_kept, keeping};
use crate::context::AppContext;
use crate::server_agents::{Answered, TerminalAsk};

/// Starts the shell of `view` with `env` through the server's tab where the server keeps the tabs of its workspace;
/// whether it does, `false` leaving it to start as before.
pub(crate) fn start(cx: &AppContext, view: &TerminalView, env: &[(String, String)]) -> bool {
    if view.joined().remote.is_some() {
        return false;
    }
    let id = view.id();
    let tabs = cx.server_tabs();
    if tabs.starting.borrow().contains(&id) {
        return true;
    }
    let tab = tabs.tab_of(&Local::Terminal(id));
    if let Some((tab, bin)) = tab
        .clone()
        .and_then(|tab| Some((tab.clone(), tabs.hosted.borrow().get(&tab)?.clone())))
    {
        start_there(cx, id, env, tab, &bin);
        return true;
    }
    let Some(client) = keeping(cx) else {
        return false;
    };
    let ask = match tab {
        Some(tab) => TerminalAsk::Start(tab),
        // A restored view joins the server's terminal it showed while that runs.
        None if ide_ui_terminal::rejoins(view).is_some() => return false,
        None => {
            let Some(controller) = cx.windows().get(view.window_id().get()) else {
                return false;
            };
            let Some(entry) = crate::window::workspaces::listed_entry(&controller) else {
                return false;
            };
            TerminalAsk::Open(
                entry.id,
                crate::server_terminal::spec(&ide_ui_terminal::spawn_options(view), env),
            )
        }
    };
    let opens = matches!(ask, TerminalAsk::Open(..));
    let back = cx.back();
    let env = env.to_vec();
    let then = crate::server_agents::on_main(move |answered: Answered| {
        back.with(|cx| answered_with(cx, id, opens, &env, answered));
    });
    let key = match opens {
        true => super::open_key(cx, &Local::Terminal(id)),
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

/// The server answered the start of view `id`'s terminal, which `opens` a new tab: the shell starts as the tab's
/// terminal, the view shows locked where the folder is not trusted, and starts as before where the server did not take
/// it. Where its answer did not come the server may have opened the tab, so no shell starts here: the view asks again
/// under the same key as the lists are read, or binds to the tab the list shows under it (F4).
fn answered_with(cx: &AppContext, id: u64, opens: bool, env: &[(String, String)], answered: Answered) {
    let tabs = cx.server_tabs();
    tabs.starting.borrow_mut().remove(&id);
    let local = Local::Terminal(id);
    if !matches!(
        answered,
        Err(ide_ui_agent::Unreached::Unanswered | ide_ui_agent::Unreached::Unknowable)
    ) {
        tabs.kept.borrow_mut().keys.remove(&local);
    }
    let entry = match &answered {
        Ok(Ok(entry)) => Some(entry),
        _ => None,
    };
    if let Some(entry) = entry.filter(|_| opens) {
        tabs.bind(&entry.id, local.clone(), None);
    }
    super::began(cx, None, None);
    let Some(view) = find(id) else {
        close_kept(cx, &local);
        return;
    };
    match answered {
        Ok(Ok(TabEntry {
            terminal: Some(terminal),
            ..
        })) => {
            tabs.prepared.borrow_mut().insert(id, terminal);
            tabs.locked.borrow_mut().remove(&id);
            crate::terminal::show_started(cx, id);
            view.spawn(env);
        }
        Ok(Ok(_)) => lock(cx, id),
        Ok(Err(_)) if !trusted(cx, &view) => lock(cx, id),
        Err(ide_ui_agent::Unreached::Unanswered | ide_ui_agent::Unreached::Unknowable) => {
            tabs.unanswered.borrow_mut().insert(id);
            view.notify(&splat_i18n::tf(
                "Das Terminal konnte nicht starten: {}",
                &[splat_i18n::t("Der Server antwortet nicht.")],
            ));
        }
        Ok(Err(_)) | Err(_) => {
            crate::terminal::show_started(cx, id);
            view.spawn(env);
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
        let Some(client) = client else {
            return answered_there(cx, id, &env, Err(ide_ui_agent::Unreached::Unreachable));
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
        Ok(Ok(_)) => return lock(cx, id),
        Ok(Err(_)) if !remote.runs_there() => return lock(cx, id),
        Ok(Err(why)) => why.0,
        Err(ide_ui_agent::Unreached::Unreachable) => splat_i18n::t("Der Server ist nicht erreichbar.").to_owned(),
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
    root.is_some_and(|root| crate::project::is_trusted(&root))
}

/// Shows view `id` locked until its folder is trusted (E441).
fn lock(cx: &AppContext, id: u64) {
    cx.server_tabs().locked.borrow_mut().insert(id);
    crate::terminal::show_locked(cx, id);
}

/// The server's terminal view `view` starts in, taken once: the one its tab answered with.
pub(crate) fn prepared(cx: &AppContext, view: u64) -> Option<u64> {
    cx.server_tabs().prepared.borrow_mut().remove(&view)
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

/// Whether view `id` waits for its folder to be trusted.
#[cfg(feature = "selftest")]
pub(crate) fn is_locked(cx: &AppContext, id: u64) -> bool {
    cx.server_tabs().locked.borrow().contains(&id)
}

/// The title of the server's tab that terminal view `view` shows, which its tab carries until the shell names it.
pub(crate) fn title_of(cx: &AppContext, view: u64) -> Option<String> {
    let kept = cx.server_tabs().kept.borrow();
    let id = kept.tab_of(&Local::Terminal(view))?;
    kept.titles.get(&id).cloned()
}
