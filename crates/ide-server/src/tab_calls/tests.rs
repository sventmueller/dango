use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_companion::{Action, Device};
use ide_core::testing::eventually;
use ide_server_agents::testing::claude_stand_in;
use ide_server_cloud::testing::identity;
use ide_wire::{NewTab, Opening, Reply, TabEntry, TerminalProgram, TerminalSpec};

use super::*;
use crate::Hub;
use crate::cloud::commands::{self, Handled};
use crate::origin::local;
use crate::tabs::workspace_list::{Remembered, Trust};

/// A program that runs until its terminal closes.
fn cat(dir: &Path) -> TerminalSpec {
    TerminalSpec {
        program: TerminalProgram::Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "exec cat".into()],
        },
        cwd: dir.to_path_buf(),
        columns: 80,
        rows: 24,
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        shell_integration: false,
        ssh_integration: false,
        scrollback: 1000,
        name: None,
    }
}

fn new_tab(key: &str, workspace: &str, opening: Opening) -> NewTab {
    NewTab {
        once: key.into(),
        workspace: workspace.into(),
        opening,
        title: None,
        at: None,
    }
}

fn tab_of(reply: Reply) -> TabEntry {
    match reply {
        Reply::Tab(entry) => entry,
        other => panic!("no tab: {other:?}"),
    }
}

fn kept_ids(hub: &Hub, workspace: &str) -> Vec<String> {
    let lists = hub.tabs().tab_lists(Some(workspace)).expect("listed");
    lists[0].tabs.iter().map(|tab| tab.id.clone()).collect()
}

#[test]
fn opening_twice_under_one_key_opens_one_tab_and_closing_ends_its_terminal() {
    let dir = ide_core::testing::Scratch::new("serve-terminal");
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = hub.tabs().list_for_test(dir.path(), true);
    let new = new_tab(
        "k-1",
        &workspace,
        Opening::Terminal {
            spec: Some(cat(dir.path())),
        },
    );
    let first = tab_of(answer(hub.work(), TabCall::Open(new.clone()), &local()));
    assert_eq!(first.title, "sh");
    let terminal = first.terminal.expect("its terminal runs");
    let again = tab_of(answer(hub.work(), TabCall::Open(new), &local()));
    assert_eq!(again, first, "a repeated key gets the first answer (E437)");
    assert_eq!(hub.terminals().list().len(), 1, "and starts nothing more");
    assert_eq!(kept_ids(&hub, &workspace), std::slice::from_ref(&first.id));

    assert_eq!(
        answer(hub.work(), TabCall::Close { tab: first.id.clone() }, &local()),
        Reply::Done
    );
    assert!(
        hub.terminals().list().iter().all(|info| info.id != terminal),
        "closing ended the terminal (E438)"
    );
    assert!(kept_ids(&hub, &workspace).is_empty());
    assert_eq!(
        answer(hub.work(), TabCall::Close { tab: first.id }, &local()),
        Reply::Done,
        "a tab that is gone counts as closed"
    );
}

#[test]
fn an_agent_tab_runs_the_clients_launch_and_closing_ends_its_session() {
    let dir = ide_core::testing::Scratch::new("serve-agent");
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = hub.tabs().list_for_test(dir.path(), true);
    let launch = ide_wire::Content::of(&claude_stand_in(dir.path())).expect("serializes");
    let opening = Opening::Agent {
        agent: "claude".into(),
        launch: Some(launch),
    };
    let entry = tab_of(answer(
        hub.work(),
        TabCall::Open(new_tab("k-agent", &workspace, opening)),
        &local(),
    ));
    let session = entry.session.expect("its session runs");
    assert_eq!(entry.title, "Claude");
    assert_eq!(
        crate::sessions::agents(hub.agents())
            .iter()
            .map(|agent| agent.id)
            .collect::<Vec<_>>(),
        [session]
    );
    let (_, kept) = hub.tabs().tab(&entry.id).expect("kept");
    let Some(Start::Agent(value)) = kept.start else {
        panic!("the launch is kept to start it again");
    };
    let launch: PortableLaunch = serde_json::from_value(value).expect("a launch");
    assert!(launch.env.is_empty(), "the client's environment is not written down");
    assert!(launch.there.is_some(), "the server's login shell gives it instead");

    close(hub.work(), &entry.id, &local());
    assert!(
        crate::sessions::agents(hub.agents()).is_empty(),
        "closing ended the session (E438)"
    );
    assert!(kept_ids(&hub, &workspace).is_empty());
}

fn untrusted() -> Reply {
    Reply::Refused(ide_wire::Refusal::coded(
        ide_wire::refusal::UNTRUSTED,
        place::not_trusted(),
    ))
}

#[test]
fn a_tab_in_an_untrusted_folder_starts_nothing_until_the_folder_is_trusted() {
    let dir = ide_core::testing::Scratch::new("serve-untrusted");
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = hub.tabs().list_for_test(dir.path(), false);
    let new = new_tab(
        "k-locked",
        &workspace,
        Opening::Terminal {
            spec: Some(cat(dir.path())),
        },
    );
    let locked = tab_of(answer(hub.work(), TabCall::Open(new), &local()));
    assert!(!locked.trusted && !locked.runs(), "listed, locked (E441)");
    assert!(hub.terminals().list().is_empty(), "nothing started (E22)");
    let start = || TabCall::Start {
        once: "k-start".into(),
        tab: locked.id.clone(),
        launch: None,
    };
    assert_eq!(
        answer(hub.work(), start(), &local()),
        untrusted(),
        "a refusal before it ran"
    );

    hub.tabs()
        .set_trusted(&workspace, true, &crate::origin::client())
        .expect("trusted");
    let started = tab_of(answer(hub.work(), start(), &local()));
    assert!(
        started.trusted && started.terminal.is_some(),
        "the same key runs once it may"
    );
    assert_eq!(started.id, locked.id);
    close(hub.work(), &started.id, &local());
}

#[test]
fn a_restored_tab_of_a_folder_no_longer_trusted_stays_locked() {
    let dir = ide_core::testing::Scratch::new("serve-restart-untrusted");
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = dir.path().join("server-state.json");
    let before = Hub::new("9.9.9", |_| {});
    before.keep_tabs(file.clone());
    let workspace = before.tabs().list_for_test(&folder, true);
    let opening = Opening::Terminal {
        spec: Some(cat(&folder)),
    };
    let opened = tab_of(answer(
        before.work(),
        TabCall::Open(new_tab("k-1", &workspace, opening)),
        &local(),
    ));
    before.terminals().close(opened.terminal.expect("runs"));
    drop(before);

    let after = Hub::new("9.9.9", |_| {});
    let trust = Arc::new(Remembered::default());
    after.tabs().use_trust(trust.clone());
    after.keep_tabs(file);
    let start = || TabCall::Start {
        once: "k-2".into(),
        tab: opened.id.clone(),
        launch: None,
    };
    assert_eq!(answer(after.work(), start(), &local()), untrusted());
    assert!(after.terminals().list().is_empty());
    trust.trust(&folder).expect("trusted");
    assert!(tab_of(answer(after.work(), start(), &local())).runs());
    close(after.work(), &opened.id, &local());
}

#[test]
fn after_a_restart_the_tab_is_there_and_starts_again() {
    let dir = ide_core::testing::Scratch::new("serve-restart");
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = dir.path().join("server-state.json");
    let before = Hub::new("9.9.9", |_| {});
    before.keep_tabs(file.clone());
    let workspace = before.tabs().list_for_test(&folder, true);
    let opening = Opening::Agent {
        agent: "claude".into(),
        launch: Some(ide_wire::Content::of(&claude_stand_in(&folder)).expect("serializes")),
    };
    let opened = tab_of(answer(
        before.work(),
        TabCall::Open(new_tab("k-1", &workspace, opening)),
        &local(),
    ));
    close_session(&before, opened.session.expect("runs"));
    drop(before);

    let after = Hub::new("9.9.9", |_| {});
    let trust = Arc::new(Remembered::default());
    trust.trust(&folder).expect("trusted");
    after.tabs().use_trust(trust);
    after.keep_tabs(file);
    let lists = after.tabs().tab_lists(Some(&workspace)).expect("listed");
    let kept = &lists[0].tabs;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].id, opened.id, "the tab outlived the server (E436)");
    assert!(!kept[0].runs());
    let call = TabCall::Start {
        once: "k-2".into(),
        tab: opened.id.clone(),
        launch: None,
    };
    let started = tab_of(answer(after.work(), call, &local()));
    assert_eq!(started.id, opened.id);
    assert!(started.session.is_some(), "started again from the kept launch");
    close(after.work(), &opened.id, &local());
}

fn close_session(hub: &Hub, session: u64) {
    let (tell, heard) = std::sync::mpsc::channel();
    hub.agents().end(
        session,
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    assert_eq!(heard.recv_timeout(Duration::from_secs(5)).ok(), Some(Ok(())));
}

#[test]
fn the_iphone_sees_a_new_tab_at_once_by_its_id_and_closes_it_everywhere() {
    let dir = ide_core::testing::Scratch::new("serve-iphone");
    let hub = Hub::new("9.9.9", |_| {});
    let mac = identity(Device::Mac);
    let ids = mac.ids();
    let workspace = hub.tabs().list_for_test(dir.path(), false);
    let place = Place::unlisted(dir.path().to_path_buf(), false);
    let opened = open_in(
        hub.work(),
        &place,
        Opening::Agent {
            agent: "claude".into(),
            launch: None,
        },
        (None, None),
        (None, &local()),
    )
    .expect("opened");
    assert_eq!(opened.session, None, "nothing runs in an untrusted folder");
    let snapshot = crate::cloud::snapshot::snapshot(&hub, &[], &mac);
    let shown = snapshot
        .sessions
        .iter()
        .find(|session| session.tab.as_deref() == Some(opened.entry.id.as_str()));
    let shown = shown.expect("a new thread shows at once, before its agent named a session (E442, B13)");
    assert_eq!(shown.id, ids.tab(&opened.entry.id));
    assert_eq!(shown.workspace, ids.workspace(dir.path()));

    let close = Action::Close {
        session: shown.id.clone(),
    };
    assert_eq!(commands::carry_out(&hub, &mac, &[], &close, Vec::new()), Handled::Done);
    assert!(
        kept_ids(&hub, &workspace).is_empty(),
        "closed on the server, so on every device"
    );
}

#[test]
fn a_second_start_of_a_tab_joins_the_one_under_way_instead_of_starting_another() {
    let dir = ide_core::testing::Scratch::new("serve-join");
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = hub.tabs().list_for_test(dir.path(), true);
    let tab = Tab::kept_new(
        ide_companion::Kind::Terminal,
        "sh",
        None,
        Some(Start::Terminal(cat(dir.path()))),
    );
    let id = tab.id.clone();
    hub.tabs().insert(dir.path(), tab, None).expect("kept");
    let gate = hub.tabs().starting().of(&id);
    let under_way = gate.lock_repairing("the test's start", |_| {});
    let second = {
        let (hub, id) = (Arc::clone(&hub), id.clone());
        std::thread::spawn(move || start(hub.work(), &id, None, &local()))
    };
    let first = hub
        .terminals()
        .open(cat(dir.path()), &ide_thread::actor::Actor::of(ide_thread::actor::LOCAL))
        .expect("the first start's terminal")
        .id;
    hub.tabs().started(&id, Backing::Terminal(first), None, None, &local());
    drop(under_way);
    let joined = second.join().expect("the second start ends").expect("it joined");
    assert_eq!(joined.terminal, Some(first), "the terminal of the start under way");
    assert_eq!(
        hub.terminals().list().len(),
        1,
        "no second terminal (or agent) for the same tab"
    );
    close(hub.work(), &id, &local());
    assert!(kept_ids(&hub, &workspace).is_empty());
}

/// A hub that keeps its state in `file` and trusts `folder`, as a server started again.
fn restarted(file: &Path, folder: &Path) -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    let trust = Arc::new(Remembered::default());
    trust.trust(folder).expect("trusted");
    hub.tabs().use_trust(trust);
    hub.keep_tabs(file.to_path_buf());
    hub
}

#[test]
fn a_repeated_open_after_a_restart_gets_the_tab_as_it_runs_now_and_never_a_second() {
    let dir = ide_core::testing::Scratch::new("serve-open-again");
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = dir.path().join("server-state.json");
    let before = restarted(&file, &folder);
    let workspace = before.tabs().list_for_test(&folder, true);
    let new = new_tab(
        "k-1",
        &workspace,
        Opening::Terminal {
            spec: Some(cat(&folder)),
        },
    );
    let first = tab_of(answer(before.work(), TabCall::Open(new.clone()), &local()));
    assert!(first.terminal.is_some(), "runs");
    assert_eq!(first.once.as_deref(), Some("k-1"), "the open's key is listed (F4)");
    drop(before);

    let after = restarted(&file, &folder);
    let again = tab_of(answer(after.work(), TabCall::Open(new.clone()), &local()));
    assert_eq!(again.id, first.id, "the same tab (C7, C8)");
    let terminal = again
        .terminal
        .expect("started again rather than naming the old terminal");
    assert!(
        after
            .terminals()
            .list()
            .iter()
            .any(|info| info.id == terminal && info.running)
    );
    assert_eq!(kept_ids(&after, &workspace), std::slice::from_ref(&first.id));

    assert_eq!(
        answer(after.work(), TabCall::Close { tab: first.id.clone() }, &local()),
        Reply::Done
    );
    drop(after);
    let late = restarted(&file, &folder);
    assert!(
        matches!(answer(late.work(), TabCall::Open(new), &local()), Reply::Refused(_)),
        "a late repeat of the open does not bring the closed tab back, also after a restart"
    );
    assert!(kept_ids(&late, &workspace).is_empty());
}

#[test]
fn an_open_cut_off_before_its_start_is_finished_by_its_repeat() {
    let dir = ide_core::testing::Scratch::new("serve-open-cut");
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = dir.path().join("server-state.json");
    let before = restarted(&file, &folder);
    let workspace = before.tabs().list_for_test(&folder, true);
    let mut tab = Tab::kept_new(Kind::Terminal, "sh", None, Some(Start::Terminal(cat(&folder))));
    tab.key = Some("k-cut".into());
    let id = tab.id.clone();
    before
        .tabs()
        .insert(&folder, tab, None)
        .expect("kept, then the server stopped");
    drop(before);

    let after = restarted(&file, &folder);
    let new = new_tab(
        "k-cut",
        &workspace,
        Opening::Terminal {
            spec: Some(cat(&folder)),
        },
    );
    let opened = tab_of(answer(after.work(), TabCall::Open(new), &local()));
    assert_eq!(opened.id, id, "the repeat finishes the open it made (C8)");
    assert!(opened.terminal.is_some());
    assert_eq!(kept_ids(&after, &workspace), std::slice::from_ref(&id));
    close(after.work(), &id, &local());
}

#[test]
fn a_close_while_the_tab_starts_ends_what_the_start_started() {
    let dir = ide_core::testing::Scratch::new("serve-close-starting");
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = hub.tabs().list_for_test(dir.path(), true);
    let launch = ide_wire::Content::of(&claude_stand_in(dir.path())).expect("serializes");
    let opening = Opening::Agent {
        agent: "claude".into(),
        launch: Some(launch),
    };
    let held = hub.agents().hold();
    let mut tab = Tab::kept_new(Kind::Agent, "Claude", Some("claude".into()), None);
    tab.key = Some("k-race".into());
    let id = tab.id.clone();
    hub.tabs().insert(dir.path(), tab, None).expect("kept");
    std::thread::scope(|scope| {
        let starting = scope.spawn(|| {
            answer(
                hub.work(),
                TabCall::Open(new_tab("k-race", &workspace, opening)),
                &local(),
            )
        });
        let closing = scope.spawn(|| close(hub.work(), &id, &local()));
        drop(held);
        closing.join().expect("closed");
        let _ = starting.join().expect("the start ended");
    });
    assert!(kept_ids(&hub, &workspace).is_empty(), "the tab stays closed");
    assert!(
        crate::sessions::agents(hub.agents()).is_empty(),
        "and nothing it started runs on (C13, F10)"
    );
}

#[test]
fn a_rename_the_server_could_not_keep_is_refused_and_taken_back() {
    let dir = ide_core::testing::Scratch::new("serve-unsaved");
    let folder = dir.path().join("app");
    let state = dir.path().join("state");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::create_dir_all(&state).expect("a folder");
    let hub = restarted(&state.join("server-state.json"), &folder);
    let workspace = hub.tabs().list_for_test(&folder, false);
    let new = new_tab("k-1", &workspace, Opening::Terminal { spec: None });
    let tab = tab_of(answer(hub.work(), TabCall::Open(new), &local()));
    let heard = Arc::new(std::sync::Mutex::new(0));
    let hearing = Arc::clone(&heard);
    hub.tabs()
        .on_tabs_changed(move |_, _| *hearing.lock().expect("counted") += 1);
    let before = hub.tabs().tab_lists(Some(&workspace)).expect("listed");
    let locked = std::fs::Permissions::from_mode(0o500);
    std::fs::set_permissions(&state, locked).expect("locked");
    let renamed = hub.tabs().rename_tab(&tab.id, "other", before[0].revision, &local());
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).expect("unlocked");
    assert!(matches!(renamed, Err(Refusal::Refused(_))), "not acknowledged (C15)");
    assert_eq!(
        hub.tabs().tab_lists(Some(&workspace)).expect("listed"),
        before,
        "taken back"
    );
    assert_eq!(*heard.lock().expect("counted"), 0, "and not published");
    hub.tabs()
        .rename_tab(&tab.id, "other", before[0].revision, &local())
        .expect("kept once it can be");
}

#[test]
fn a_close_the_server_could_not_keep_is_refused_and_its_terminal_runs_on() {
    let dir = ide_core::testing::Scratch::new("serve-unclosed");
    let folder = dir.path().join("app");
    let state = dir.path().join("state");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::create_dir_all(&state).expect("a folder");
    let hub = restarted(&state.join("server-state.json"), &folder);
    let workspace = hub.tabs().list_for_test(&folder, true);
    let spec = Some(cat(&folder));
    let new = new_tab("k-1", &workspace, Opening::Terminal { spec });
    let tab = tab_of(answer(hub.work(), TabCall::Open(new), &local()));
    let close = || answer(hub.work(), TabCall::Close { tab: tab.id.clone() }, &local());
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o500)).expect("locked");
    let refused = close();
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).expect("unlocked");
    assert!(refused.is_refused_as(refusal::FAILED), "{refused:?}");
    assert_eq!(kept_ids(&hub, &workspace), std::slice::from_ref(&tab.id));
    assert_eq!(hub.terminals().list().len(), 1);
    assert_eq!(close(), Reply::Done);
    assert!(kept_ids(&hub, &workspace).is_empty() && hub.terminals().list().is_empty());
    assert_eq!(close(), Reply::Done, "one that is gone counts as closed");
}

#[test]
fn a_terminal_that_ends_as_it_starts_is_not_kept_as_running() {
    let dir = ide_core::testing::Scratch::new("serve-brief");
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = hub.tabs().list_for_test(dir.path(), true);
    let brief = TerminalSpec {
        program: TerminalProgram::Command {
            program: "/usr/bin/true".into(),
            args: Vec::new(),
        },
        ..cat(dir.path())
    };
    for round in 0..20 {
        let spec = Some(brief.clone());
        let new = new_tab(&format!("k-{round}"), &workspace, Opening::Terminal { spec });
        tab_of(answer(hub.work(), TabCall::Open(new), &local()));
    }
    let stopped = || (kept_ids(&hub, &workspace).iter()).all(|id| hub.tabs().tab(id).expect("kept").1.stopped);
    eventually(Duration::from_secs(30), "no ended terminal stays", || {
        stopped() && hub.terminals().list().is_empty()
    });
}

#[test]
fn a_tab_of_a_trusted_workspace_starts_nothing_in_an_untrusted_one() {
    let dir = ide_core::testing::Scratch::new("serve-elsewhere");
    let (trusted, other) = (dir.path().join("trusted"), dir.path().join("other"));
    std::fs::create_dir_all(&trusted).expect("a folder");
    std::fs::create_dir_all(&other).expect("a folder");
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().list_for_test(&other, false);
    let workspace = hub.tabs().list_for_test(&trusted, true);
    let launch = Content::of(&claude_stand_in(&other)).expect("a launch");
    let openings = [
        Opening::Terminal {
            spec: Some(cat(&other)),
        },
        Opening::Agent {
            agent: "claude".into(),
            launch: Some(launch),
        },
    ];
    for (round, opening) in openings.into_iter().enumerate() {
        let new = new_tab(&format!("k-{round}"), &workspace, opening);
        let refused = answer(hub.work(), TabCall::Open(new), &local());
        assert!(refused.is_refused_as(refusal::UNTRUSTED), "{refused:?}");
    }
    assert!(hub.terminals().list().is_empty() && kept_ids(&hub, &workspace).is_empty());
    let spec = Some(cat(&trusted));
    let new = new_tab("k-own", &workspace, Opening::Terminal { spec });
    assert!(
        tab_of(answer(hub.work(), TabCall::Open(new), &local()))
            .terminal
            .is_some()
    );
}

#[test]
fn a_registered_terminal_the_server_no_longer_holds_is_not_kept_as_running() {
    let dir = ide_core::testing::Scratch::new("serve-register-gone");
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = hub.tabs().list_for_test(dir.path(), true);
    let gone = 7;
    assert!(!hub.terminals().holds(gone));
    let known = ide_wire::KnownTab {
        workspace,
        kind: ide_wire::TabKind::Terminal,
        title: "zsh".into(),
        agent: None,
        conversation: None,
        session: None,
        terminal: Some(gone),
        launch: None,
        opened_once: None,
    };
    let entry = tab_of(answer(hub.work(), TabCall::Register(known.clone()), &local()));
    assert!(!entry.runs(), "terminal {gone} belongs to an earlier run of the server");
    let again = tab_of(answer(hub.work(), TabCall::Register(known), &local()));
    assert_eq!(again, entry, "asked again after a lost answer it is the same tab");
}
