//! The Mac's tabs over a restart of the server (docs/phase-30.md stage 5): a prompt in flight at each point a kill can
//! cut it, open tabs of every kind, an open and a close on their way, settings changing, the server's state lost, and
//! the app and the server starting again together. Each ends with every prompt run once or given back, no spinner
//! left, no prompt left waiting, and every tab once on both sides.

use std::path::Path;

use ide_session::HandleCall;
use ide_ui_agent::headless::Headless;

use super::tests::gone_out;
use super::{WAIT, World, image};

/// A world whose first tab runs as the server's tab of a trusted workspace (E437).
fn kept_world(name: &str) -> World {
    let mut world = World::bare(name);
    let folder = world.agent.folder();
    world.workspace(&folder, true);
    world.open_tab(None);
    world
}

/// Waits until every prompt of `texts` reached the agent once and every tab rests.
fn settled(world: &mut World, texts: &[&str]) {
    world.settle("each prompt run and every tab at rest", |world| {
        texts
            .iter()
            .all(|text| world.agent.prompted(text) == 1 || given_back(world, text))
            && world
                .agent_tabs()
                .iter()
                .all(|tab| tab.queued().is_empty() && tab.unclear().is_empty() && !tab.running() && !tab.handed())
    });
    world.verdict(texts);
}

fn given_back(world: &World, text: &str) -> bool {
    (world.agent_tabs().iter()).any(|tab| tab.shown().given_back.iter().any(|m| m.text == text))
}

/// Sets every prompt's call in the copied state `state` back to running, as a kill before its end was on the disk.
fn unended_prompts(state: &Path) {
    let file = state.join("server-session-calls.json");
    let mut calls: Vec<serde_json::Value> = ide_core::atomic_write::read_json(&file)
        .expect("the calls read")
        .unwrap_or_default();
    for call in calls.iter_mut().filter(|call| call.get("prompt").is_some()) {
        call["reply"] = serde_json::Value::Null;
    }
    ide_core::atomic_write::write_json(&file, &calls).expect("the calls are written");
}

/// Sets every handle's call in the copied state `state` back to running.
fn unended_handles(state: &Path) {
    let file = state.join("server-session-calls.json");
    let mut calls: Vec<serde_json::Value> = ide_core::atomic_write::read_json(&file)
        .expect("the calls read")
        .unwrap_or_default();
    let handle = |call: &serde_json::Value| call["key"].as_str().is_some_and(|key| key.starts_with("handle:"));
    for call in calls.iter_mut().filter(|call| handle(call)) {
        call["reply"] = serde_json::Value::Null;
    }
    ide_core::atomic_write::write_json(&file, &calls).expect("the calls are written");
}

#[test]
fn a_prompt_held_on_its_way_when_the_server_stops_goes_out_once_after_it_started_again() {
    let mut world = kept_world("r-begin");
    let before = world.there(&world.tab());
    world.net.delay(super::super::calls::ASKS);
    let tab = world.tab();
    world.send_in(&tab, "never arrived", vec![image(b"picture one")]);
    assert_eq!(tab.unclear(), ["never arrived"]);
    world.restart_server(|_| {});
    settled(&mut world, &["never arrived"]);
    assert!(gone_out(&world.tab(), "never arrived"));
    assert_ne!(
        world.there(&world.tab()),
        before,
        "the tab runs a session of the new server (F1)"
    );
    assert_eq!(world.agent.prompted("never arrived"), 1);
}

#[test]
fn a_prompt_the_server_ran_but_had_not_ended_when_it_stopped_is_never_run_twice() {
    let mut world = kept_world("r-begun");
    world.net.lose(super::super::calls::ASKS + 1);
    world.send("ran, end not kept");
    world.settle("the prompt to reach the agent", |world| {
        world.agent.prompted("ran, end not kept") == 1
    });
    world.restart_server(unended_prompts);
    world.settle("the prompt to settle", |world| world.tab().unclear().is_empty());
    world.heartbeat();
    assert_eq!(
        world.agent.prompted("ran, end not kept"),
        1,
        "it does not run again (F2, F12)"
    );
    let tab = world.tab();
    let back = tab.shown().given_back.iter().any(|m| m.text == "ran, end not kept");
    assert!(
        gone_out(&tab, "ran, end not kept") || (back && !tab.shown().notices.is_empty()),
        "it settled as gone out, or went back to the user saying it stays unclear: {:?} unclear {:?} queued {:?}",
        tab.shown(),
        tab.unclear(),
        tab.queued()
    );
}

#[test]
fn a_prompt_whose_answer_was_lost_is_settled_by_where_its_turn_stands_after_the_restart() {
    let mut world = kept_world("r-handoff");
    world.net.lose(super::super::calls::ASKS + 1);
    let tab = world.tab();
    world.send_in(&tab, "ran unheard", vec![image(b"picture two")]);
    assert_eq!(tab.unclear(), ["ran unheard"]);
    world.settle("the prompt to reach the agent", |world| {
        world.agent.prompted("ran unheard") == 1
    });
    world.restart_server(|_| {});
    world.send("typed after the restart");
    settled(&mut world, &["ran unheard", "typed after the restart"]);
    assert!(
        gone_out(&world.tab(), "ran unheard"),
        "asked again under its id in the new session, it settled by its turn and did not come back (F2, F3)"
    );
}

#[test]
fn a_prompt_the_server_took_into_its_queue_goes_out_once_from_its_disk_after_the_restart() {
    let mut world = kept_world("r-queued");
    world.agent.hold(true);
    world.send("held turn");
    world.settle("the held turn to run", |world| world.agent.prompted("held turn") == 1);
    let tab = world.tab();
    tab.hand_over(super::message("queued with picture", vec![image(b"picture three")]));
    world.pump.drain();
    assert!(tab.handed(), "the server answered for it, which keeps it (C1, C2)");
    assert_eq!(world.agent.prompted("queued with picture"), 0);
    world.agent.hold(false);
    world.restart_server(|_| {});
    world.tab().bring_to_front();
    settled(&mut world, &["held turn", "queued with picture"]);
    assert!(gone_out(&world.tab(), "queued with picture"));
    assert!(
        !world.tab().running(),
        "no spinner is left from the turn the kill cut off"
    );
}

#[test]
fn a_prompt_delivered_while_its_answer_was_lost_is_not_sent_again_after_the_restart() {
    let mut world = kept_world("r-delivered");
    world.agent.hold(true);
    world.net.lose(super::super::calls::ASKS + 1);
    world.send("delivered unheard");
    world.settle("the prompt to reach the agent", |world| {
        world.agent.prompted("delivered unheard") == 1
    });
    world.agent.hold(false);
    world.restart_server(|_| {});
    settled(&mut world, &["delivered unheard"]);
    assert!(gone_out(&world.tab(), "delivered unheard"));
    assert!(!world.tab().running());
}

/// The titles and order of the Mac's tabs of `workspace`.
fn shown(world: &World, workspace: &str) -> Vec<(String, String)> {
    (world.mac.windows.iter())
        .filter(|win| win.workspace == workspace)
        .map(|win| (format!("{:?}", win.local), win.title.clone()))
        .collect()
}

/// The ids of the server's tabs of `workspace`, in its order.
fn listed(world: &World, workspace: &str) -> Vec<String> {
    let lists = world
        .server()
        .direct
        .tabs(Some(workspace), WAIT)
        .expect("the server lists the tabs");
    lists.into_iter().flat_map(|list| list.tabs).map(|tab| tab.id).collect()
}

#[test]
fn open_tabs_of_every_kind_come_back_once_in_their_order_after_the_restart() {
    let mut world = World::bare("r-tabs");
    let (trusted, untrusted) = (world.dir.path().join("work"), world.dir.path().join("strange"));
    let work = world.workspace(&trusted, true);
    let strange = world.workspace(&untrusted, false);
    world.agent.hold(true);
    let busy = world.open_tab(Some(&trusted));
    world.send_in(&busy, "busy turn", Vec::new());
    let idle = world.open_tab(Some(&trusted));
    world.open_terminal(&work, &trusted);
    world.follow();
    world.open_untrusted(&strange, &untrusted);
    world.settle("the busy turn to run", |world| world.agent.prompted("busy turn") == 1);
    let (before_work, before_strange) = (shown(&world, &work), shown(&world, &strange));
    let (listed_work, listed_strange) = (listed(&world, &work), listed(&world, &strange));
    world.agent.hold(false);
    world.restart_server(|_| {});
    world.settle_all();
    assert_eq!(
        shown(&world, &work),
        before_work,
        "no tab doubled or vanished, titles and order kept"
    );
    assert_eq!(shown(&world, &strange), before_strange);
    assert_eq!(
        listed(&world, &work),
        listed_work,
        "the server registered nothing twice (R162)"
    );
    assert_eq!(listed(&world, &strange), listed_strange);
    assert!(!busy.running(), "the turn the kill cut off leaves no spinner");
    world.send_in(&idle, "after the restart", Vec::new());
    busy.bring_to_front();
    settled(&mut world, &["busy turn", "after the restart"]);
    assert!(
        busy.is_live() && idle.is_live(),
        "the stopped tabs started on a prompt and in front"
    );
    let locked = world
        .agent_tabs()
        .into_iter()
        .find(|tab| tab.locked())
        .expect("the untrusted tab shows");
    assert!(!locked.is_live(), "nothing starts in the untrusted folder (E441)");
    assert_eq!(listed(&world, &work).len(), 3);
}

#[test]
fn a_tab_opened_as_the_server_stopped_binds_instead_of_opening_twice() {
    let mut world = World::bare("r-open");
    let folder = world.agent.folder();
    let workspace = world.workspace(&folder, true);
    let tab = world.unbound_tab(&workspace, &folder);
    world.restart_server(|_| {});
    assert_eq!(
        listed(&world, &workspace).len(),
        1,
        "the server kept the tab it opened under the key"
    );
    assert_eq!(shown(&world, &workspace).len(), 1, "the Mac bound its tab to it (F4)");
    world.send_in(&tab, "into the kept tab", Vec::new());
    settled(&mut world, &["into the kept tab"]);
    assert_eq!(listed(&world, &workspace).len(), 1, "starting it opened no second tab");
    assert_eq!(shown(&world, &workspace).len(), 1);
}

#[test]
fn a_close_the_server_did_not_take_is_sent_again_after_its_restart_and_the_apps() {
    let mut world = World::bare("r-close");
    let folder = world.agent.folder();
    let workspace = world.workspace(&folder, true);
    let gone = world.open_tab(None);
    world.open_tab(None);
    world.follow();
    let local = world.mac.windows[0].local.clone();
    world.cut();
    world.close_tab(&local);
    drop(gone);
    world.relaunch();
    world.restart_server(|_| {});
    world.settle_all();
    assert_eq!(
        listed(&world, &workspace).len(),
        1,
        "the kept close reached the server (C11, F5)"
    );
    assert_eq!(shown(&world, &workspace).len(), 1, "the closed tab did not come back");
    world.settle("the close to be done with once the list lacks it", |world| {
        world.mac.tabs.kept().closing.is_empty()
    });
}

#[test]
fn settings_confirmed_before_the_restart_hold_after_it_and_an_unclear_change_is_final() {
    let mut world = kept_world("r-settings");
    world.settle("the agent to name its conversation", |world| {
        world.tab().thread().session().is_some()
    });
    let tab = world.tab();
    let conversation = tab.thread().session().map(str::to_owned).unwrap_or_default();
    tab.pick_model("claude-opus-5-5");
    tab.pick_effort("high");
    tab.pick_mode("plan");
    world.settle("the picks to reach the agent", |world| {
        world.agent.asked("set_model") == 1 && world.agent.asked("set_permission_mode") == 1
    });
    world.net.lose(super::super::calls::ASKS);
    let unclear = world.handle_call(HandleCall::SetPermissionMode("acceptEdits".into()));
    assert_eq!(unclear.recv_timeout(WAIT).expect("the handle answers"), None);
    let handle = world.handle();
    world.restart_server(unended_handles);
    let switches = world.agent.asked("set_permission_mode");
    handle.ask_after_unclear();
    world.pump.drain();
    tab.bring_to_front();
    world.send("after the settings");
    settled(&mut world, &["after the settings"]);
    let started = world.agent.starts();
    assert!(started.len() >= 2, "the agent started again: {started:?}");
    let last = started.last().expect("a start");
    assert!(
        last.contains(&format!("={conversation}")),
        "the conversation goes on under its id, resumed or, without a transcript, afresh (F1): {last}"
    );
    assert!(
        last.contains("--model=claude-opus-5-5"),
        "the confirmed model holds (F9): {last}"
    );
    assert!(
        last.contains("--effort=high"),
        "the confirmed effort holds (F9): {last}"
    );
    assert!(
        last.contains("--permission-mode=plan"),
        "the confirmed mode holds (F9): {last}"
    );
    assert_eq!(
        world.agent.asked("set_permission_mode"),
        switches,
        "the server said the change stays unclear, so it is not asked again (F12)"
    );
}

#[test]
fn a_server_that_lost_its_state_gets_the_macs_tabs_registered_again_instead_of_closing_them() {
    let mut world = World::bare("r-epoch");
    let folder = world.agent.folder();
    let workspace = world.workspace(&folder, true);
    world.open_tab(None);
    world.open_tab(None);
    world.follow();
    world.send("before the loss");
    settled(&mut world, &["before the loss"]);
    world.settle("each tab to know its conversation, which registers it", |world| {
        world.agent_tabs().iter().all(|tab| tab.thread().session().is_some())
    });
    world.restart_server(older_backup);
    world.settle("the Mac's tabs listed again", |world| {
        listed(world, &workspace).len() == 2
    });
    world.settle_all();
    assert_eq!(
        world.agent_tabs().len(),
        2,
        "the Mac closed none of its tabs (C16, F15)"
    );
    assert_eq!(shown(&world, &workspace).len(), 2);
    world.send("after the loss");
    settled(&mut world, &["before the loss", "after the loss"]);
    assert_eq!(listed(&world, &workspace).len(), 2, "no tab doubled");
}

/// Loses the state file in the copied state `state`, leaving a backup that lacks each workspace's newest tab, as one
/// from before its open; the server starts over it under a new generation.
fn older_backup(state: &Path) {
    let file = state.join("server-state.json");
    std::fs::remove_file(&file).expect("the state was kept");
    let backup = state.join("server-state.json.bak");
    let mut kept: serde_json::Value = ide_core::atomic_write::read_json(&backup)
        .expect("the backup reads")
        .expect("a backup");
    for workspace in kept["workspaces"].as_array_mut().into_iter().flatten() {
        if let Some(tabs) = workspace["tabs"].as_array_mut() {
            tabs.pop();
        }
    }
    ide_core::atomic_write::write_json(&backup, &kept).expect("the backup is written");
}

#[test]
fn the_app_and_the_server_starting_again_together_lose_nothing_and_read_a_gap_whole() {
    let mut world = kept_world("r-both");
    world.send("before both");
    settled(&mut world, &["before both"]);
    world.cut();
    world.send("queued while away");
    world.server_again(|_| {});
    world.net.connect(&world.server().endpoint.clone());
    world.net.lose_reads(1);
    world.relaunch();
    world.tab().bring_to_front();
    settled(&mut world, &["before both", "queued while away"]);
    world.send("after both");
    world.net.lose_reads(1);
    settled(&mut world, &["before both", "queued while away", "after both"]);
    assert!(
        world.gaps >= 1,
        "a read lost after the restart was read whole (C23, F19)"
    );
    world.settle_all();
    assert!(world.converged(&world.tab()));
}

#[test]
fn against_a_protocol_3_server_a_restart_still_loses_and_doubles_nothing() {
    let mut world = World::speaking("r-protocol-3", 3);
    assert!(
        !world.net.client().expect("a connection").keeps_tabs(),
        "the server keeps no tabs for it (E443)"
    );
    world.open_tab(None);
    world.net.lose(super::super::calls::ASKS + 1);
    world.send("unheard on protocol 3");
    world.settle("the prompt to reach the agent", |world| {
        world.agent.prompted("unheard on protocol 3") == 1
    });
    world.restart_server(|_| {});
    world.send("after the restart on protocol 3");
    settled(
        &mut world,
        &["unheard on protocol 3", "after the restart on protocol 3"],
    );
    assert!(
        world.mac.windows.len() == 1,
        "no tab came from a list the server does not keep (F16)"
    );
}

impl World {
    /// A Mac tab of `workspace` whose open reached the server under its key while its answer did not come back, as
    /// when the server stopped right after it (F4).
    fn unbound_tab(&mut self, workspace: &str, folder: &Path) -> std::rc::Rc<Headless> {
        let thread = ide_thread::ThreadId::new();
        let tab = self.agent_tab(thread.clone(), folder);
        tab.rest();
        self.push_agent(thread.clone(), folder, workspace.to_owned(), "claude".into(), &tab);
        let launch = self.agent.launch();
        let opening = ide_server::TabOpening::Agent {
            agent: "claude",
            launch: Some(&launch),
        };
        let key = crate::server_tabs::plan::agent_key(thread.as_str());
        let opened = self
            .server()
            .direct
            .open_tab(&key, workspace, opening, None, None, WAIT);
        assert!(matches!(opened, ide_server::SessionOutcome::Answered(_)), "{opened:?}");
        tab
    }

    /// Has another device open an agent tab in the untrusted `folder` of `workspace`, which the Mac follows and shows
    /// locked (E441).
    fn open_untrusted(&mut self, workspace: &str, folder: &Path) {
        let launch = self.agent.launch_in(folder);
        let opening = ide_server::TabOpening::Agent {
            agent: "claude",
            launch: Some(&launch),
        };
        let key = format!("other-{}", ide_thread::ThreadId::new());
        let opened = self
            .server()
            .direct
            .open_tab(&key, workspace, opening, None, None, WAIT);
        assert!(matches!(opened, ide_server::SessionOutcome::Answered(_)), "{opened:?}");
        self.follow();
    }

    /// A server and a Mac that offers protocols only up to `newest`, without tabs.
    fn speaking(name: &str, newest: u32) -> World {
        let world = World::bare(name);
        world.net.speak_up_to(newest);
        world.net.cut();
        world.net.connect(&world.server().endpoint.clone());
        world
    }
}
