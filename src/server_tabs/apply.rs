//! What the plan says, carried out in the windows and towards the server.

use std::rc::Rc;
use std::sync::Arc;

use ide_server::{Client, TabChange};
use ide_ui_common::workspace_host::TabId;
use ide_wire::{TabEntry, TabKind, TabList};
use objc2_app_kit::NSEvent;

use super::flow::{Goes, goes, held_back};
use super::plan::{self, Local, Shown, Step};
use super::{ASK, read, window_of};
use crate::window::AppContext;
use crate::window::WindowController;

/// The server a list came from: the app's own, or a remote workspace's machine's by its stand-ins folder.
#[derive(Clone)]
pub(super) struct Source {
    pub(super) client: Arc<Client>,
    pub(super) bin: Option<std::path::PathBuf>,
}

/// Makes the windows show `lists` of the app's server.
pub(super) fn lists(cx: &Rc<AppContext>, client: &Arc<Client>, lists: &[TabList]) {
    let source = Source {
        client: Arc::clone(client),
        bin: None,
    };
    let epoch = lists.first().map_or("", |list| list.epoch.as_str());
    took_in(cx, None, epoch, lists);
    for list in lists {
        let Some(entry) = cx.server_workspaces().entry(&list.workspace) else {
            continue;
        };
        let shown = window_of(cx, &entry.folder);
        let coming = || cx.workspaces().is_coming(cx.server_workspaces(), &entry.folder);
        let opens = || {
            let mut kept = cx.server_tabs().bindings.kept().clone();
            (plan::plan(list, None, &[], &mut kept).iter()).any(|step| matches!(step, Step::Open(_)))
        };
        match (goes(shown.is_some(), coming, opens), shown) {
            (Goes::Window, Some(controller)) => follow(cx, &controller, list, &source),
            (Goes::Behind, _) => {
                let (listed, source) = (list.clone(), source.clone());
                super::open_behind(cx, &list.workspace, entry.folder.clone(), move |controller| {
                    follow(controller.context(), controller, &listed, &source);
                });
            }
            (Goes::Window | Goes::Later | Goes::Nowhere, _) => {}
        }
    }
}

/// Takes in that `server`'s lists `lists` keep its state under `epoch`: where the server lost what it kept, its tabs
/// are registered anew instead of closed; the closes it has not taken yet go again; and terminals whose open got no
/// answer ask again under their key.
pub(super) fn took_in(cx: &AppContext, server: Option<&std::path::Path>, epoch: &str, lists: &[TabList]) {
    let renewed = cx.server_tabs().bindings.kept_mut().new_epoch(server, epoch);
    if renewed {
        super::closes::forget(cx.server_tabs().bindings.renew(server));
    }
    super::closes::took_in(cx, server, lists);
    let unanswered = cx.server_tabs().starts.take_unanswered();
    for view in (unanswered.into_iter()).filter_map(|id| cx.terminals().views().find(id)) {
        crate::terminal::wake(cx, &view);
    }
}

/// Makes `controller`'s window show `list` of `source`; an agent tab that lost its session as the server started
/// again joins it once the server runs its tab again, and one that waits rests on a session asleep there.
pub(super) fn follow(cx: &Rc<AppContext>, controller: &WindowController, list: &TabList, source: &Source) {
    // Saved tabs open one per frame; planned before the last, the server's tabs would open beside them.
    if controller.folder().is_loading() || controller.restoring().later() || controller.restoring().is_restoring() {
        return;
    }
    let shown = shown(controller);
    let (steps, running) = {
        let mut kept = cx.server_tabs().bindings.kept_mut();
        let steps = plan::plan(
            list,
            source.bin.as_deref(),
            &shown.iter().map(|(tab, _)| tab.clone()).collect::<Vec<_>>(),
            &mut kept,
        );
        let running: Vec<(Local, bool)> = (list.tabs.iter())
            .filter(|entry| entry.kind == TabKind::Agent && entry.runs())
            .filter_map(|entry| Some((kept.bound.get(&entry.id).cloned()?, sleeps(cx, source, entry))))
            .collect();
        (steps, running)
    };
    carry(cx, controller, &shown, steps, list, source);
    for (tab, _) in &shown {
        if let Local::Terminal(id) = tab.local
            && cx.server_tabs().starts.take_awaiting(id)
            && let Some(view) = cx.terminals().views().find(id)
        {
            crate::terminal::wake(cx, &view);
        }
    }
    for agent in ide_ui_agent::of_workspace(cx.agent(), controller) {
        let local = Local::Agent(agent.thread_id().to_string());
        match running.iter().find(|(running, _)| *running == local) {
            Some((_, true)) => ide_ui_agent::server_tab_rests(&agent),
            Some((_, false)) => ide_ui_agent::server_tab_runs(&agent),
            None => {}
        }
    }
}

/// Whether the session of `source`'s tab `entry` sleeps there.
fn sleeps(cx: &AppContext, source: &Source, entry: &TabEntry) -> bool {
    (entry.session).is_some_and(|there| crate::server_agents::sleeps(cx, source.bin.as_deref(), there))
}

/// The agent and terminal tabs of `controller`'s window in the order of its documents, with the document of each.
fn shown(controller: &WindowController) -> Vec<(Shown, TabId)> {
    let agents = ide_ui_agent::of_workspace(controller.context().agent(), controller);
    let mut shown = Vec::new();
    for id in controller.tabs().ids() {
        if let Some(agent) = agents.iter().find(|agent| agent.tab() == Some(id)) {
            let thread = agent.view_snapshot();
            shown.push((
                Shown {
                    local: Local::Agent(agent.thread_id().to_string()),
                    title: agent.title(),
                    conversation: agent.session_id(),
                    agent: Some(thread.agent().to_owned()),
                    terminal: None,
                    started: true,
                },
                id,
            ));
        } else if let Some(view) = crate::terminal::of_document(controller, id).filter(|v| v.joined().remote.is_none())
        {
            shown.push((
                Shown {
                    local: Local::Terminal(view.id()),
                    title: view.label(),
                    conversation: None,
                    agent: None,
                    terminal: view.joined().server.or_else(|| ide_ui_terminal::rejoins(&view)),
                    started: view.is_started(),
                },
                id,
            ));
        }
    }
    shown
}

/// Carries out `steps` in `controller`'s window, whose agent and terminal tabs are `shown`; the window's tab in front
/// stays in front.
fn carry(
    cx: &Rc<AppContext>,
    controller: &WindowController,
    shown: &[(Shown, TabId)],
    steps: Vec<Step>,
    list: &TabList,
    source: &Source,
) {
    let (later, steps) = held_back(steps, NSEvent::pressedMouseButtons() & 1 != 0);
    if !later.is_empty() {
        let (back, bin) = (cx.back(), source.bin.clone());
        ide_ui_common::util::live::after_drag(move || {
            back.with(|cx| read_again(cx, bin.as_deref()));
        });
    }
    let mut front = controller.tabs().selected();
    // An agent may know no past session of a conversation without a prompt, whose tab only the server opens again.
    let lost_front = controller.restoring().take_lost_front();
    let document = |local: &Local| shown.iter().find(|(tab, _)| tab.local == *local).map(|(_, id)| *id);
    let mut opened = false;
    let is_key = || controller.window().is_some_and(|window| window.isKeyWindow());
    let key = is_key();
    for step in steps {
        match step {
            Step::Bind(id, _) => cx.server_tabs().bindings.hosted(&id, source.bin.as_deref()),
            Step::Open(entry) => {
                // A terminal there may start as it opens, which asks the server the tab is noted at.
                cx.server_tabs().bindings.hosted(&entry.id, source.bin.as_deref());
                let beside = cx.server_tabs().bindings.kept().beside(list, &entry.id);
                let beside = beside.and_then(|(local, after)| Some((document_of(cx, controller, &local)?, after)));
                let open = || match beside {
                    Some((id, after)) => {
                        controller
                            .tabs()
                            .open_beside(id, after, || open(cx, controller, &entry, source));
                    }
                    None => open(cx, controller, &entry, source),
                };
                if key {
                    open();
                } else {
                    controller.tabs().open_in_place(open);
                }
                if lost_front.is_some() && entry.conversation == lost_front {
                    front = controller.tabs().selected();
                }
                opened = true;
            }
            Step::Close(local) => {
                if let Some(id) = document(&local) {
                    controller.tabs().close_elsewhere(id);
                }
            }
            Step::Retitle(Local::Agent(thread), title) => {
                let agent = ide_ui_agent::of_workspace(cx.agent(), controller).into_iter();
                if let Some(agent) = agent.into_iter().find(|agent| agent.thread_id().to_string() == thread) {
                    agent.set_title(&title);
                }
            }
            Step::Retitle(Local::Terminal(_), _) => {}
            Step::Rename(id, title, revision) => {
                change(cx, source, move |client| client.rename_tab(&id, &title, revision, ASK));
            }
            Step::Move(id, to, revision) => change(cx, source, move |client| client.move_tab(&id, to, revision, ASK)),
            Step::Register(local, known) => register(cx, source, local, known),
            Step::Reorder(locals) => {
                let ids: Vec<TabId> = locals.iter().filter_map(document).collect();
                if ids.len() == locals.len() && controller.tabs().put_in_order(&ids) {
                    cx.server_tabs().bindings.kept_mut().ordered(list);
                }
            }
        }
    }
    if let Some(front) = front.filter(|_| opened) {
        if is_key() {
            controller.tabs().select(front);
        } else {
            controller.tabs().open_in_place(|| controller.tabs().select(front));
        }
    }
}

/// The document of the tab `local` in `controller`'s window, also of one opened since the plan was made.
pub(super) fn document_of(cx: &AppContext, controller: &WindowController, local: &Local) -> Option<TabId> {
    match local {
        Local::Agent(thread) => (ide_ui_agent::of_workspace(cx.agent(), controller).into_iter())
            .find(|agent| agent.thread_id().to_string() == *thread)
            .and_then(|agent| agent.tab()),
        Local::Terminal(view) => cx.terminals().tab_of(*view),
    }
}

/// Opens the server's tab `entry` in `controller`'s window: an agent tab that joins its session, or continues its
/// conversation once it comes to the front where nothing runs or the session sleeps, and shows locked in a folder the
/// user does not trust; a terminal that joins the server's.
fn open(cx: &AppContext, controller: &WindowController, entry: &TabEntry, source: &Source) {
    let tabs = cx.server_tabs();
    match &entry.kind {
        TabKind::Agent => {
            let name = entry.agent.as_deref().unwrap_or(ide_session::agents::CLAUDE);
            let agent = ide_ui_agent::Agent::of_thread(name);
            let title = Some(entry.title.clone()).filter(|title| title != agent.name());
            let resume = entry.conversation.clone().map(|session| ide_ui_agent::Resume {
                session,
                thread: None,
                title: title.clone(),
                transcript: None,
                agent: Some(name.to_owned()),
            });
            // A tab is bound before its session starts, which runs as the server's tab.
            let tab = match resume {
                Some(resume) if !entry.runs() || sleeps(cx, source, entry) => {
                    ide_ui_agent::restore_agent(cx.agent(), controller, agent, resume)
                }
                resume => ide_ui_agent::open_agent(cx.agent(), controller, agent, resume),
            };
            if let Some(tab) = tab {
                tabs.bindings
                    .bind(&entry.id, Local::Agent(tab.thread_id().to_string()), Some(&entry.title));
                if let Some(title) = title {
                    tab.set_title(&title);
                }
            }
        }
        TabKind::Terminal => {
            let folder = controller.folder().project_root();
            let view = crate::terminal::open_kept(controller, folder.as_deref(), &|view| {
                tabs.bindings.bind(&entry.id, Local::Terminal(view), Some(&entry.title));
            });
            if let Some(tab) = cx.terminals().tab_of(view.id()).filter(|_| view.title().is_none()) {
                controller.tabs().set_title(tab, &entry.title);
            }
        }
        TabKind::Unknown(_) => {}
    }
}

/// Reads the lists of the server with the stand-ins folder `bin`, or of the app's, and follows them.
fn read_again(cx: &AppContext, bin: Option<&std::path::Path>) {
    match bin {
        Some(bin) => super::follow_there(cx, bin),
        None => read(cx),
    }
}

/// Sends a change of a title or a place; one the server's tabs moved past is read again and planned anew.
fn change(
    cx: &AppContext,
    source: &Source,
    call: impl FnOnce(&Client) -> Result<TabChange, ide_server::AskError> + Send + 'static,
) {
    let (client, bin) = (Arc::clone(&source.client), source.bin.clone());
    let back = cx.back();
    let then = crate::server_agents::on_main(move |stale: bool| {
        if stale {
            back.with(|cx| read_again(cx, bin.as_deref()));
        }
    });
    crate::server_link::off_main(move || {
        let changed = call(&client);
        then(matches!(changed, Ok(TabChange::Stale(_))));
    });
}

/// Puts `local`, which the Mac opened without the server, on the server's list, or finds the tab there that is it.
fn register(cx: &AppContext, source: &Source, local: Local, known: ide_wire::KnownTab) {
    let (client, bin) = (Arc::clone(&source.client), source.bin.clone());
    cx.server_tabs().bindings.kept_mut().registering.insert(local.clone());
    let back = cx.back();
    let registered = local.clone();
    let then = crate::server_agents::on_main(move |entry: Option<TabEntry>| {
        back.with(|cx| {
            let tabs = cx.server_tabs();
            tabs.bindings.kept_mut().registering.remove(&registered);
            if let Some(entry) = entry {
                tabs.bindings.bind(&entry.id, registered, Some(&entry.title));
                tabs.bindings.hosted(&entry.id, bin.as_deref());
            }
        });
    });
    crate::server_link::off_main(move || {
        let registered = client.register_tab(&known, ASK);
        then(
            registered
                .inspect_err(|why| ide_core::diag::report("server tabs", format!("{why:?}")))
                .ok(),
        );
    });
}
