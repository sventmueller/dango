//! Server restarts around the server's own tabs (docs/phase-30.md, stage 5): a new thread cut off while it starts
//! (C8, F8), open tabs that keep their ids and take prompts to them (F7) with the mode their agent confirmed (F9), a
//! mode switch the restart cut off (C9, F18), an iPhone that comes back with its outbox after restarts (C10, C18), two
//! restarts in a row and damaged or unreadable files at a restart (C6, C25, C15, C16).

use std::time::Duration;

use base64::Engine;
use ide_companion::prompts::{Sending, Unsent};
use ide_companion::{Action, Answered, COMMAND_LIFETIME_MS, Command, Outcome};
use ide_session::{Command as SessionCommand, HandleCall, PortableLaunch};

use super::World;
use crate::tabs::Start;

impl World {
    /// Command `action` the direct way as the iPhone sends it now, under id `id`.
    fn command(&self, id: &str, action: Action) -> (Command, Answered) {
        let command = Command {
            id: id.to_owned(),
            sent: self.now(),
            action,
            spoken: false,
        };
        let answered = self.server().direct(&command);
        (command, answered)
    }

    pub(super) fn session_of(&self, tab: &str) -> Option<u64> {
        self.tab(tab).filter(|kept| !kept.stopped).and_then(|kept| kept.session)
    }

    /// Waits until the agents' thread did what was asked of it before, as a question to it is answered after.
    pub(super) fn agents_caught_up(&self, session: u64) {
        let _ = crate::sessions::command(self.server().hub.agents(), session, SessionCommand::Thread);
    }

    /// Waits until the agent of `session` said that it took the prompt of command `id`, which the server then lets go
    /// of.
    pub(super) fn agent_takes(&self, id: &str, session: u64) {
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while self.server().hub.agents().holds_prompt(id) {
            assert!(std::time::Instant::now() < until, "the agent took {id}");
            self.agents_caught_up(session);
        }
    }

    /// The mode tab `tab` starts again with, as the server keeps it.
    fn kept_mode(&self, tab: &str) -> Option<String> {
        let Some(Start::Agent(start)) = self.tab(tab)?.start else {
            return None;
        };
        serde_json::from_value::<PortableLaunch>(start).ok()?.choices.mode
    }

    /// Ends the session of tab `tab`, which stays as stopped.
    fn stop_tab(&self, tab: &str) {
        let session = self.session_of(tab).expect("the tab runs");
        let (tell, ended) = std::sync::mpsc::channel();
        self.server().hub.agents().end(
            session,
            Box::new(move |reply| {
                let _ = tell.send(reply);
            }),
        );
        assert_eq!(ended.recv_timeout(Duration::from_secs(30)), Ok(Ok(())), "ended");
    }

    /// The text of the user lines the screen shows, in their order.
    pub(super) fn user_lines(&self) -> Vec<String> {
        (self.phone.shown.iter().flat_map(|view| &view.lines))
            .filter(|line| line.role == ide_companion::Role::User)
            .map(|line| line.text.trim().to_owned())
            .collect()
    }
}

pub(super) fn new_thread(workspace: &str, prompt: &str) -> Action {
    Action::NewThread {
        workspace: workspace.to_owned(),
        agent: "claude".into(),
        prompt: Some(prompt.to_owned()),
        images: Vec::new(),
    }
}

#[test]
fn a_new_thread_cut_off_while_it_starts_opens_one_tab_and_sends_its_prompt_once() {
    let (mut world, workspace, _) = World::with_tab("e2e-new-thread");
    let (shown, _) = world.folder_of(&workspace);

    // Cut after its id went on the disk, before its tab opened: it opens now.
    let early = Command {
        id: "n-early".into(),
        sent: world.now(),
        action: new_thread(&shown, "opened after the restart"),
        spoken: false,
    };
    let once = world.server().hub.companion().once();
    once.begin(
        &early.id,
        (early.sent, ide_core::clock::now_ms_f64()),
        crate::cloud::run_once::Sort::Lasting,
    );
    world.crash();
    assert_eq!(world.server().direct(&early).outcome, Outcome::Done);
    assert_eq!(
        world.server().direct(&early).outcome,
        Outcome::Done,
        "a repeat runs nothing"
    );

    // Cut after its tab started, before its prompt was noted: the repeat sends it into that tab.
    let started = Command {
        id: "n-started".into(),
        sent: world.now(),
        action: new_thread(&shown, "sent into the started tab"),
        spoken: false,
    };
    let once = world.server().hub.companion().once();
    once.begin(
        &started.id,
        (started.sent, ide_core::clock::now_ms_f64()),
        crate::cloud::run_once::Sort::Lasting,
    );
    world.open_tab(&workspace, &started.id);
    world.crash();
    let again = world.server().direct(&started);
    assert_eq!(
        again.outcome,
        Outcome::Done,
        "no note says it went, so it goes now (F8)"
    );

    // Its answer lost after it ran: the repeat hears done.
    let (done, answered) = world.command("n-done", new_thread(&shown, "ran before the restart"));
    assert_eq!(answered.outcome, Outcome::Done);
    world.server().hub.companion().once().flush();
    world.crash();
    assert_eq!(world.server().direct(&done).outcome, Outcome::Done);

    let early = world
        .server()
        .hub
        .tabs()
        .by_key("n-early")
        .and_then(|tab| world.tab(&tab));
    assert_eq!(early.map(|tab| tab.title).as_deref(), Some("opened after the restart"));

    let tabs = world.tabs_of(&workspace);
    for key in ["n-early", "n-started", "n-done"] {
        let opened = world.server().hub.tabs().by_key(key);
        assert!(opened.is_some(), "{key} has its tab");
    }
    assert_eq!(tabs.len(), 4, "the first tab and one for each command (C8): {tabs:?}");
    let sent = world.sent_lines();
    for text in ["opened after the restart", "ran before the restart"] {
        assert_eq!(sent.get(text), Some(&1), "{text}");
    }
    assert_eq!(
        sent.get("sent into the started tab"),
        Some(&1),
        "once, into the tab it opened (F8)"
    );
}

#[test]
fn a_new_thread_s_images_reach_its_agent_once_also_where_the_command_comes_again() {
    let (mut world, workspace, _) = World::with_tab("e2e-new-thread-images");
    let (shown, _) = world.folder_of(&workspace);
    let opening = |text: &str, id: &str| {
        let mut action = new_thread(&shown, text);
        if let Action::NewThread { images, .. } = &mut action {
            *images = ide_companion::jpegs([None]);
            images[0].data = Some(base64::engine::general_purpose::STANDARD.encode(super::tabbed::photo(id, 0)));
        }
        action
    };
    for (id, text) in [("n-photo", "like this"), ("n-only", "")] {
        let (command, answered) = world.command(id, opening(text, id));
        assert_eq!(answered.outcome, Outcome::Done);
        world.server().hub.companion().once().flush();
        world.crash();
        assert_eq!(world.server().direct(&command).outcome, Outcome::Done);
        assert_eq!(world.images_with(text), [super::tabbed::photo(id, 0)], "{id}");
    }
    assert_eq!(world.tabs_of(&workspace).len(), 3, "one tab for each command");
}

#[test]
fn open_tabs_keep_their_ids_over_a_restart_and_take_prompts_with_their_confirmed_mode() {
    let (mut world, workspace, running) = World::with_tab("e2e-kept-tabs");
    let stopped = world.open_tab(&workspace, "k-stopped");
    let elsewhere = world.workspace("untrusted", false);
    let untrusted = world.open_tab(&elsewhere, "k-untrusted");
    assert!(
        untrusted.session.is_none(),
        "nothing starts in an untrusted folder (E22)"
    );
    let mode = Action::SetMode {
        session: world.tab_id(&stopped.id),
        mode: "plan".into(),
    };
    assert_eq!(world.command("m-plan", mode).1.outcome, Outcome::Done);
    world.agents_caught_up(stopped.session.expect("runs"));
    assert_eq!(
        world.kept_mode(&stopped.id).as_deref(),
        Some("plan"),
        "confirmed, so kept (F9)"
    );
    world.stop_tab(&stopped.id);
    world.send("before the restart");

    let before: Vec<String> = world
        .snapshot()
        .sessions
        .into_iter()
        .map(|session| session.id)
        .collect();
    world.crash();
    assert_eq!(world.tabs_of(&workspace), [running.id.clone(), stopped.id.clone()]);
    assert_eq!(world.tabs_of(&elsewhere), std::slice::from_ref(&untrusted.id));
    let after: Vec<String> = world
        .snapshot()
        .sessions
        .into_iter()
        .map(|session| session.id)
        .collect();
    for tab in [&running.id, &stopped.id, &untrusted.id] {
        let id = world.tab_id(tab);
        assert_eq!(before.iter().filter(|shown| **shown == id).count(), 1, "{id} before");
        assert_eq!(after.iter().filter(|shown| **shown == id).count(), 1, "{id} after (F7)");
    }

    let to_running = world.send("to the old id");
    assert!(world.phone.outbox.get(&to_running).is_none(), "it reached the tab (F7)");
    world.phone.rebind(&world.tab_id(&stopped.id));
    let to_stopped = world.send("to the stopped tab");
    assert!(world.phone.outbox.get(&to_stopped).is_none());
    let last = world.starts().last().cloned().unwrap_or_default();
    assert!(
        last.contains("--permission-mode=plan"),
        "resumed in its confirmed mode (F9): {last}"
    );
    world.phone.rebind(&world.tab_id(&untrusted.id));
    let to_untrusted = world.send("to the untrusted tab");
    let row = world
        .phone
        .rows(world.now())
        .get(&to_untrusted)
        .map(|shown| shown.state.clone());
    assert!(matches!(row, Some(Sending::Refused(_))), "refused with why: {row:?}");
    let verdict = world.verdict();
    let ran: Vec<&str> = (verdict.iter())
        .filter(|(_, ran, _)| *ran == 1)
        .map(|(s, _, _)| s.text.as_str())
        .collect();
    assert_eq!(
        ran,
        ["before the restart", "to the old id", "to the stopped tab"],
        "{verdict:?}"
    );
}

#[test]
fn a_mode_switch_the_restart_cut_off_stays_unclear_and_starts_nothing_in_it() {
    let (mut world, _, tab) = World::with_tab("e2e-mode-cut");
    let session = tab.session.expect("runs");
    let mute = world.dir.path().join("agent").join("mute");
    std::fs::write(&mute, b"").expect("muted");
    let switch = Command {
        id: "m-cut".into(),
        sent: world.now(),
        action: Action::SetMode {
            session: world.tab_id(&tab.id),
            mode: "plan".into(),
        },
        spoken: false,
    };
    let once = world.server().hub.companion().once();
    once.begin(
        &switch.id,
        (switch.sent, ide_core::clock::now_ms_f64()),
        crate::cloud::run_once::Sort::Lasting,
    );
    let call = HandleCall::SetPermissionMode("plan".into());
    world.server().hub.agents().handle(session, call, Box::new(|_| {}));
    world.agents_caught_up(session);
    world.crash();
    std::fs::remove_file(&mute).expect("unmuted");

    assert_eq!(
        crate::launching::remembered_mode(world.server().hub.tabs(), "claude"),
        None
    );
    assert_ne!(
        world.kept_mode(&tab.id).as_deref(),
        Some("plan"),
        "not confirmed, not kept (C9)"
    );
    let again = world.server().direct(&switch);
    assert!(
        again.unclear,
        "unclear for good, not refused or run again (F18): {again:?}"
    );
    let id = world.send("after the cut switch");
    assert!(world.phone.outbox.get(&id).is_none());
    let last = world.starts().last().cloned().unwrap_or_default();
    assert!(!last.contains("plan"), "the tab started without the switch: {last}");

    let fresh = Action::SetMode {
        session: world.tab_id(&tab.id),
        mode: "plan".into(),
    };
    assert_eq!(world.command("m-fresh", fresh).1.outcome, Outcome::Done);
    assert_eq!(
        crate::launching::remembered_mode(world.server().hub.tabs(), "claude").as_deref(),
        Some("plan")
    );
    world.verdict();
}

#[test]
fn an_iphone_offline_over_restarts_comes_back_with_its_outbox_in_order() {
    let (mut world, _, _) = World::with_tab("e2e-offline");
    world.send("while online");
    world.net.direct = false;
    world.sky().set_offline(true);
    world.send("written offline");
    world.send_with("with a photo offline", 1);
    world.crash();
    world.crash();
    world.relaunch();
    world.advance(Duration::from_secs(120));
    world.settle_direct();
    assert!(world.phone.outbox.queues(world.now()).is_empty(), "everything went");
    world.read_direct();
    assert!(
        world.user_lines().contains(&"written offline".to_owned()),
        "the first went out first"
    );
    assert_eq!(
        world.images_with("with a photo offline").len(),
        1,
        "into the turn the first began"
    );

    world.sky().set_offline(true);
    world.net.direct = false;
    let late = world.send("too late to go");
    world.advance(Duration::from_secs_f64(COMMAND_LIFETIME_MS / 1000.0));
    world.step(Duration::from_secs(2));
    let fresh = world.send("after coming back");
    let row = world
        .phone
        .rows(world.now())
        .get(&late)
        .map(|shown| shown.state.clone());
    assert_eq!(
        row,
        Some(Sending::Unsent(Unsent::Expired)),
        "kept as not sent, not dropped (C18)"
    );
    assert!(world.phone.outbox.get(&fresh).is_some(), "the new one waits beside it");
    assert!(
        world.phone.outbox.get(&late).is_some(),
        "it stays for the user to take back"
    );
    // The iPhone's clock ran a lifetime ahead of the server's here, so nothing is sent any more.
    world
        .submissions
        .retain(|submission| submission.id != fresh && submission.id != late);
    world.verdict();
}

#[test]
fn a_prompt_waiting_on_the_server_survives_two_restarts_in_a_row_and_goes_once() {
    let (mut world, workspace, tab) = World::with_tab("e2e-twice");
    world.send("keeps the agent busy");
    world.hold_queue(tab.session.expect("runs"));
    let queued = world.send_with("waits through two restarts", 1);
    assert!(world.phone.outbox.get(&queued).is_none(), "done while queued (C1)");
    world.crash();
    let session = world.session_of(&tab.id).expect("started again for its waiting prompt");
    world.agents_caught_up(session);
    world.stop_server();
    world.start_server();
    assert_eq!(world.tabs_of(&workspace), std::slice::from_ref(&tab.id));
    world.read_direct();
    assert_eq!(
        world.images_with("waits through two restarts").len(),
        1,
        "once, with its photo"
    );
    world.verdict();
}

#[test]
fn damaged_and_unreadable_files_at_a_restart_run_nothing_twice_and_lose_no_tab() {
    let (mut world, workspace, tab) = World::with_tab("e2e-damaged");
    let epoch = |world: &World| {
        world.server().hub.tabs().tab_lists(Some(&workspace)).expect("listed")[0]
            .epoch
            .clone()
    };
    world.net.direct = false;
    world.sky().set_offline(true);
    let cut = world.send("cut with the file");
    world.begin(&cut);
    let first = epoch(&world);
    let number = tab.session.expect("runs");
    world.crash_with(|dir| {
        std::fs::write(dir.join("server-commands.json"), b"{ not json").expect("damaged");
        super::tabbed::forget_logs(&dir.join("server-commands.json"));
        std::fs::write(dir.join("server-state.json"), b"{ not json").expect("damaged");
    });
    assert_eq!(
        world.tabs_of(&workspace),
        std::slice::from_ref(&tab.id),
        "from the backup (C15)"
    );
    assert_ne!(epoch(&world), first, "a new epoch clients notice (C16)");
    world.settle_icloud();
    let row = world.phone.rows(world.now()).get(&cut).map(|shown| shown.state.clone());
    assert_eq!(
        row,
        Some(Sending::Unclear),
        "sent before the damage, so it may have run (C25)"
    );
    world.settle_direct();
    let row = world.phone.rows(world.now()).get(&cut).map(|shown| shown.state.clone());
    assert_eq!(row, Some(Sending::Unclear), "the direct way says the same");
    // Long enough ago that no difference of the clocks puts what the iPhone sends now before it.
    world.crash_with(|dir| {
        let long_ago = ide_core::clock::now_ms_f64() - 10.0 * 60.0 * 1000.0;
        let note = crate::journal::unsure_note(&dir.join("server-commands.json"));
        std::fs::write(note, long_ago.to_string()).expect("aged");
    });
    let fresh = world.send("after the damage");
    assert!(world.phone.outbox.get(&fresh).is_none());
    assert!(
        world.session_of(&tab.id).is_some_and(|now| now > number),
        "numbers never repeat (C16)"
    );

    world.crash_with(|dir| {
        let file = dir.join("server-commands.json");
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o000)).expect("locked");
    });
    let blocked = world.send("while the file is locked");
    let row = world
        .phone
        .rows(world.now())
        .get(&blocked)
        .map(|shown| shown.state.clone());
    assert!(
        matches!(row, Some(Sending::Refused(_))),
        "not run, with why (C6): {row:?}"
    );
    let file = world.server_dir().join("server-commands.json");
    std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o600)).expect("unlocked");
    assert_eq!(world.retry(&blocked), ide_companion::prompts::Retry::New);
    world.verdict();
}
