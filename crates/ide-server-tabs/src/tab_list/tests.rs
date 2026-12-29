use std::path::Path;
use std::sync::{Arc, Mutex};

use ide_companion::{Backing, Kind, Report, ReportedTab, ReportedWorkspace, Status};
use ide_core::LockRepairing;
use ide_wire::{KnownTab, TabKind};

use super::*;
use crate::Inserted;
use crate::workspace_list::Remembered;
use ide_server_common::origin::Origin;

/// The user at the server's own machine.
fn local() -> ide_thread::actor::Actor {
    Origin::Local.actor()
}

/// The changes of a workspace's tabs a test heard.
type Heard = Arc<Mutex<Vec<(String, u64)>>>;

/// Tabs with the trusted workspace `/w/app` on the list, hearing each change of its tabs.
fn listed() -> (Tabs, String, Heard) {
    let tabs = Tabs::default();
    let id = tabs.list_for_test(Path::new("/w/app"), true);
    let heard: Heard = Arc::default();
    let hearing = Arc::clone(&heard);
    tabs.on_tabs_changed(move |workspace, revision| {
        hearing
            .lock_repairing("the heard changes", |_| {})
            .push((workspace.to_owned(), revision));
    });
    (tabs, id, heard)
}

fn agent_tab(title: &str) -> Tab {
    Tab::kept_new(Kind::Agent, title, Some("claude".into()), None)
}

fn titles(tabs: &Tabs, workspace: &str) -> Vec<String> {
    let lists = tabs.tab_lists(Some(workspace)).unwrap();
    lists[0].tabs.iter().map(|tab| tab.title.clone()).collect()
}

fn reported(client: &str, kind: Kind, backing: Backing, tab: Option<&str>) -> ReportedTab {
    ReportedTab {
        client: client.into(),
        kind,
        title: client.into(),
        detail: String::new(),
        status: Status::Idle,
        agent: (kind == Kind::Agent).then(|| "claude".into()),
        finished: 0,
        backing,
        thread: None,
        modes: Vec::new(),
        sandboxed: false,
        command: None,
        tab: tab.map(str::to_owned),
    }
}

fn report(workspace: &str, tabs: Vec<ReportedTab>) -> Report {
    Report {
        workspaces: vec![ReportedWorkspace {
            client: "local-1".into(),
            workspace: Some(workspace.into()),
            folder: "/w/app".into(),
            tabs,
            ..ReportedWorkspace::default()
        }],
        companion: true,
        accounts: None,
    }
}

#[test]
fn a_tab_exists_from_its_opening_in_its_place_and_each_change_raises_the_revision() {
    let (tabs, workspace, heard) = listed();
    let first = agent_tab("A");
    let first_id = first.id.clone();
    assert_eq!(
        tabs.insert(Path::new("/w/app"), first, None),
        Ok(Inserted::New(first_id.clone()))
    );
    tabs.insert(Path::new("/w/app"), agent_tab("B"), None).expect("kept");
    tabs.insert(Path::new("/w/app"), agent_tab("C"), Some(1)).expect("kept");
    assert_eq!(titles(&tabs, &workspace), ["A", "C", "B"]);
    let list = tabs.tab_lists(None).unwrap();
    assert_eq!(list[0].revision, 3);
    assert_eq!(
        *heard.lock_repairing("the heard changes", |_| {}),
        [(workspace.clone(), 1), (workspace.clone(), 2), (workspace.clone(), 3)]
    );
    let entry = &list[0].tabs[0];
    assert_eq!(entry.id, first_id);
    assert_eq!(entry.id.len(), 32);
    assert_eq!(
        (entry.kind.clone(), entry.session, entry.conversation.as_deref()),
        (TabKind::Agent, None, None)
    );
    assert!(
        !entry.runs(),
        "nothing runs before it started, and still it is listed (B13)"
    );
    assert!(entry.trusted);

    let started = tabs
        .started(&first_id, Backing::Agent("conv".into()), Some(9), None, &local())
        .unwrap();
    assert_eq!(
        (started.session, started.conversation.as_deref()),
        (Some(9), Some("conv"))
    );
    assert_eq!(tabs.tab_lists(None).unwrap()[0].revision, 4);
    assert_eq!(
        tabs.tab_lists(Some("nope")),
        Err(Refusal::Unknown),
        "a workspace the list does not have"
    );
}

#[test]
fn renaming_and_moving_name_the_revision_they_saw() {
    let (tabs, workspace, _) = listed();
    for title in ["A", "B", "C"] {
        tabs.insert(Path::new("/w/app"), agent_tab(title), None).expect("kept");
    }
    let list = tabs.tab_lists(Some(&workspace)).unwrap().remove(0);
    let a = list.tabs[0].id.clone();
    assert_eq!(
        tabs.rename_tab(&a, "Parser", list.revision + 1, &local()),
        Err(Refusal::Stale(list.revision))
    );
    assert_eq!(
        tabs.rename_tab(&a, "  ", list.revision, &local()),
        Err(Refusal::Refused("a tab needs a title".into()))
    );
    tabs.rename_tab(&a, "Parser", list.revision, &local()).unwrap();
    assert_eq!(
        tabs.move_tab(&a, 2, list.revision, &local()),
        Err(Refusal::Stale(list.revision + 1))
    );
    tabs.move_tab(&a, 2, list.revision + 1, &local()).unwrap();
    assert_eq!(titles(&tabs, &workspace), ["B", "C", "Parser"]);
    assert_eq!(
        tabs.move_tab("gone", 0, list.revision + 2, &local()),
        Err(Refusal::Unknown)
    );
    assert!(tabs.take_tab(&a, &local()).unwrap().is_some());
    assert!(
        tabs.take_tab(&a, &local()).unwrap().is_none(),
        "closing twice finds nothing the second time"
    );
    assert_eq!(titles(&tabs, &workspace), ["B", "C"]);
}

#[test]
fn the_servers_tabs_outlive_a_restart_stopped_with_their_conversation() {
    let dir = ide_core::testing::Scratch::new("listed-restart");
    let file = dir.path().join("server-state.json");
    let tabs = Tabs::default();
    tabs.keep_in(file.clone());
    let workspace = tabs.list_for_test(Path::new("/w/app"), true);
    let named = agent_tab("Named");
    let unnamed = agent_tab("Unnamed");
    let terminal = Tab::kept_new(Kind::Terminal, "zsh", None, None);
    let ids = [named.id.clone(), unnamed.id.clone(), terminal.id.clone()];
    for tab in [named, unnamed, terminal] {
        tabs.insert(Path::new("/w/app"), tab, None).expect("kept");
    }
    tabs.started(&ids[0], Backing::Agent("conv".into()), Some(5), None, &local());
    tabs.started(&ids[1], Backing::Agent(String::new()), Some(6), None, &local());
    tabs.started(&ids[2], Backing::Terminal(3), None, None, &local());
    assert!(tabs.tab_lists(None).unwrap()[0].tabs.iter().all(TabEntry::runs));

    let again = Tabs::default();
    again.keep_in(file);
    let list = again.tab_lists(Some(&workspace)).unwrap().remove(0);
    let listed: Vec<&str> = list.tabs.iter().map(|tab| tab.id.as_str()).collect();
    assert_eq!(
        listed, ids,
        "every tab of the server stays, also one whose agent never named its session (B13)"
    );
    assert!(
        list.tabs.iter().all(|tab| !tab.runs()),
        "their sessions and terminals ended with the server"
    );
    assert_eq!(
        list.tabs[0].conversation.as_deref(),
        Some("conv"),
        "which a start resumes"
    );
    let (_, terminal) = again.tab(&ids[2]).unwrap();
    assert!(terminal.stopped);
    assert!(
        !terminal.same(&Tab::new(Kind::Terminal, "zsh", Backing::Terminal(3), None, None)),
        "a new terminal of the same number is another one"
    );
}

#[test]
fn an_older_file_makes_the_tabs_the_server_opened_its_own_and_keeps_a_copy() {
    let dir = ide_core::testing::Scratch::new("listed-migrate");
    let file = dir.path().join("server-state.json");
    let older = r#"{"version":2,"revision":4,"workspaces":[
        {"id":"0123456789abcdef0123456789abcdef","folder":"/w/app","name":"app","path":"/w/app","remote":null,
         "trusted":false,"runs_untrusted":false,"tabs":[
            {"kind":"Terminal","title":"zsh","backing":{"terminal":3},"agent":null,"session":null,"pending":true},
            {"kind":"Agent","title":"Claude","backing":{"agent":"conv"},"agent":"claude","session":7,"pending":true},
            {"kind":"Agent","title":"Codex","backing":{"agent":""},"agent":"codex","session":8,"pending":true},
            {"kind":"Agent","title":"Shown","backing":{"agent":"mac"},"agent":"claude","session":null,"pending":false}
         ]},
        {"folder":"/w/loose","name":"loose","path":"loose","remote":null,"trusted":false,"runs_untrusted":false,"tabs":[
            {"kind":"Terminal","title":"sh","backing":{"terminal":5},"agent":null,"session":null,"pending":true}
        ]}
    ]}"#;
    std::fs::write(&file, older).unwrap();
    let tabs = Tabs::default();
    tabs.use_trust(Arc::new(Remembered::default()));
    tabs.keep_in(file.clone());
    assert!(dir.path().join("server-state.v2.json").exists());
    let kept = tabs.kept();
    assert_eq!(kept.version, crate::workspace_list::VERSION);
    assert_eq!(kept.workspaces.len(), 2);
    assert!(
        !kept.workspaces[1].owned(),
        "a passing entry of a file with ids gets none"
    );
    assert!(kept.workspaces[1].tabs[0].kept());
    let app = &kept.workspaces[0];
    let shown: Vec<(&str, bool)> = app.tabs.iter().map(|tab| (tab.title.as_str(), tab.kept())).collect();
    assert_eq!(
        shown,
        [("zsh", true), ("Claude", true), ("Shown", false)],
        "the unnamed one cannot be resumed"
    );
    assert!(
        app.tabs
            .iter()
            .filter(|tab| tab.kept())
            .all(|tab| tab.stopped && tab.session.is_none())
    );

    let again = Tabs::default();
    again.use_trust(Arc::new(Remembered::default()));
    again.keep_in(file);
    assert_eq!(
        again.tab_lists(None),
        tabs.tab_lists(None),
        "migrated once, read back with the same ids"
    );
}

#[test]
fn registering_finds_the_tab_the_server_has_instead_of_adding_one() {
    let (tabs, workspace, _) = listed();
    let known = |kind: TabKind, terminal: Option<u64>, session: Option<u64>, conversation: Option<&str>| KnownTab {
        workspace: workspace.clone(),
        agent: (kind == TabKind::Agent).then(|| "claude".into()),
        kind,
        title: "t".into(),
        conversation: conversation.map(str::to_owned),
        session,
        terminal,
        launch: None,
        opened_once: None,
    };
    let terminal = tabs
        .register(known(TabKind::Terminal, Some(4), None, None), None, &local())
        .unwrap();
    assert_eq!(terminal.terminal, Some(4));
    let again = tabs
        .register(known(TabKind::Terminal, Some(4), None, None), None, &local())
        .unwrap();
    assert_eq!(again.id, terminal.id, "the same terminal again (R162)");

    let opened = agent_tab("Opened");
    let opened_id = opened.id.clone();
    tabs.insert(Path::new("/w/app"), opened, None).expect("kept");
    tabs.started(&opened_id, Backing::Agent(String::new()), Some(11), None, &local());
    let by_session = tabs
        .register(known(TabKind::Agent, None, Some(11), Some("conv-11")), None, &local())
        .unwrap();
    assert_eq!(by_session.id, opened_id);
    assert_eq!(by_session.conversation.as_deref(), Some("conv-11"));
    let by_conversation = tabs
        .register(known(TabKind::Agent, None, None, Some("conv-11")), None, &local())
        .unwrap();
    assert_eq!(by_conversation.id, opened_id);

    tabs.report(
        1,
        report(
            &workspace,
            vec![reported("c-1", Kind::Agent, Backing::Agent("mac-conv".into()), None)],
        ),
    );
    let reported_tab = tabs
        .register(known(TabKind::Agent, None, None, Some("mac-conv")), None, &local())
        .unwrap();
    let listed = tabs.tab_lists(Some(&workspace)).unwrap().remove(0);
    assert_eq!(
        listed.tabs.len(),
        3,
        "the reported tab became the server's, not a second one"
    );
    assert!(listed.tabs.iter().any(|tab| tab.id == reported_tab.id));
    let kept = tabs.kept();
    assert_eq!(kept.workspaces[0].tabs.len(), 3);
    assert!(
        tabs.register(known(TabKind::Agent, None, None, None), None, &local())
            .is_ok_and(|tab| !tab.runs())
    );
    let unknown = KnownTab {
        workspace: "nope".into(),
        ..known(TabKind::Terminal, None, None, None)
    };
    assert_eq!(tabs.register(unknown, None, &local()), Err(Refusal::Unknown));
}

#[test]
fn a_client_follows_the_list_and_its_report_orders_and_closes_nothing() {
    let (tabs, workspace, _) = listed();
    let first = agent_tab("First");
    let second = agent_tab("Second");
    let (first_id, second_id) = (first.id.clone(), second.id.clone());
    tabs.insert(Path::new("/w/app"), first, None).expect("kept");
    tabs.insert(Path::new("/w/app"), second, None).expect("kept");
    tabs.started(&first_id, Backing::Agent("one".into()), Some(1), None, &local());
    tabs.started(&second_id, Backing::Agent("two".into()), Some(2), None, &local());
    let shown = vec![
        reported("c-2", Kind::Agent, Backing::Agent("other".into()), Some(&second_id)),
        reported("c-9", Kind::Terminal, Backing::Client, None),
    ];
    tabs.report(1, report(&workspace, shown));
    let kept = tabs.kept();
    let order: Vec<(&str, bool)> = kept.workspaces[0]
        .tabs
        .iter()
        .map(|tab| (tab.title.as_str(), tab.client.is_some()))
        .collect();
    assert_eq!(
        order,
        [("First", false), ("Second", true), ("c-9", true)],
        "the server's order, then the client's own"
    );

    tabs.report(1, report(&workspace, Vec::new()));
    assert_eq!(
        titles(&tabs, &workspace),
        ["First", "Second"],
        "only closing takes a tab off"
    );
    tabs.client_gone(1);
    assert_eq!(titles(&tabs, &workspace), ["First", "Second"]);
    tabs.prune(|_| false);
    let list = tabs.tab_lists(Some(&workspace)).unwrap().remove(0);
    assert_eq!(
        list.tabs.len(),
        2,
        "an ended session stops the tab, it does not close it"
    );
    assert!(list.tabs.iter().all(|tab| !tab.runs()));
}

#[test]
fn a_tab_in_an_untrusted_folder_is_listed_as_such() {
    let tabs = Tabs::default();
    let workspace = tabs.list_for_test(Path::new("/w/new"), false);
    tabs.insert(Path::new("/w/new"), agent_tab("Locked"), None)
        .expect("kept");
    let list = tabs.tab_lists(Some(&workspace)).unwrap().remove(0);
    assert!(!list.tabs[0].trusted);
    assert!(!list.tabs[0].runs());
}

#[test]
fn an_ended_terminal_stops_its_tab() {
    let (tabs, workspace, _) = listed();
    let terminal = Tab::kept_new(Kind::Terminal, "zsh", None, None);
    let id = terminal.id.clone();
    tabs.insert(Path::new("/w/app"), terminal, None).expect("kept");
    tabs.started(&id, Backing::Terminal(8), None, None, &local());
    tabs.terminal_ended(7);
    assert_eq!(tabs.entry_of(&id).unwrap().terminal, Some(8));
    tabs.terminal_ended(8);
    let entry = tabs.entry_of(&id).unwrap();
    assert_eq!(entry.terminal, None);
    assert_eq!(titles(&tabs, &workspace), ["zsh"]);
}

#[test]
fn an_ended_session_stops_its_tab_and_keeps_its_conversation() {
    let (tabs, _, _) = listed();
    let tab = agent_tab("Claude");
    let id = tab.id.clone();
    tabs.insert(Path::new("/w/app"), tab, None).expect("kept");
    tabs.started(&id, Backing::Agent("c1".into()), Some(5), None, &local());
    tabs.session_ended(4, &local());
    assert_eq!(tabs.entry_of(&id).unwrap().session, Some(5));
    tabs.session_ended(5, &local());
    let entry = tabs.entry_of(&id).unwrap();
    assert!(!entry.runs(), "starting it starts the conversation anew");
    assert_eq!(entry.conversation.as_deref(), Some("c1"));
}

#[test]
fn a_report_names_no_tab_of_the_servers() {
    let (tabs, workspace, _) = listed();
    let shown = agent_tab("The server's");
    let id = shown.id.clone();
    tabs.insert(Path::new("/w/app"), shown, None).expect("kept");
    tabs.started(&id, Backing::Agent("conv".into()), Some(3), None, &local());
    let mut renamed = reported("c-2", Kind::Agent, Backing::Agent("conv".into()), None);
    renamed.title = "Ignored".into();
    tabs.report(1, report(&workspace, vec![renamed]));
    assert_eq!(titles(&tabs, &workspace), ["The server's"], "C22");
}

#[test]
fn registering_under_an_open_key_binds_the_tab_that_open_made() {
    let (tabs, workspace, _) = listed();
    let mut opened = agent_tab("Opened");
    opened.key = Some("k-open".into());
    let id = opened.id.clone();
    tabs.insert(Path::new("/w/app"), opened, None).expect("kept");
    let known = KnownTab {
        workspace: workspace.clone(),
        kind: TabKind::Agent,
        title: "Opened".into(),
        agent: Some("claude".into()),
        conversation: None,
        session: None,
        terminal: None,
        launch: None,
        opened_once: Some("k-open".into()),
    };
    let bound = tabs.register(known, None, &local()).expect("registered");
    assert_eq!(bound.id, id, "no second tab for an open whose answer went missing (F4)");
    assert_eq!(bound.once.as_deref(), Some("k-open"));
    assert_eq!(titles(&tabs, &workspace).len(), 1);
}

#[test]
fn a_tab_keeps_who_opened_changed_and_closed_it() {
    let dir = ide_core::testing::Scratch::new("listed-authors");
    let file = dir.path().join("server-state.json");
    let tabs = Tabs::default();
    tabs.keep_in(file.clone());
    let workspace = tabs.list_for_test(Path::new("/w/app"), true);
    let by = |device: &str| Actor {
        device: Some(device.to_owned()),
        ..Actor::of(ide_thread::actor::PHONE)
    };
    let known = KnownTab {
        workspace,
        kind: TabKind::Agent,
        title: "t".into(),
        agent: Some("claude".into()),
        conversation: Some("conv".into()),
        session: None,
        terminal: None,
        launch: None,
        opened_once: Some("k-1".into()),
    };
    let tab = tabs.register(known.clone(), None, &by("a")).unwrap();
    assert_eq!(tabs.register(known, None, &by("b")).unwrap().id, tab.id);
    let authors = |tabs: &Tabs| {
        let tab = tabs.tab(&tab.id).unwrap().1;
        (tab.opened_by, tab.changed_by)
    };
    assert_eq!(
        authors(&tabs),
        (Some(by("a")), None),
        "a repeat does not make it another's"
    );
    let revision = tabs.tab_lists(None).unwrap()[0].revision;
    tabs.rename_tab(&tab.id, "Parser", revision, &by("b")).unwrap();
    assert_eq!(authors(&tabs).1, Some(by("b")));
    tabs.started(&tab.id, Backing::Agent("conv".into()), Some(4), None, &by("c"));
    assert_eq!(authors(&tabs).1, Some(by("c")));
    tabs.session_ended(4, &by("d"));
    tabs.flush();

    let after = Tabs::default();
    after.keep_in(file);
    assert_eq!(authors(&after), (Some(by("a")), Some(by("d"))), "and over a restart");
    after.take_tab(&tab.id, &by("e")).unwrap().unwrap();
    assert_eq!(after.kept().closed["k-1"].by, Some(by("e")));
}

#[test]
fn a_closed_tabs_key_from_an_earlier_version_still_reads() {
    let closed: std::collections::BTreeMap<String, Closed> = serde_json::from_str(r#"{"k":7}"#).unwrap();
    assert_eq!(closed["k"], Closed { at: 7, by: None });
    let written = serde_json::to_string(&closed).unwrap();
    let read: std::collections::BTreeMap<String, Closed> = serde_json::from_str(&written).unwrap();
    assert_eq!(read, closed);
}

#[test]
fn a_tab_closed_by_what_runs_in_it_leaves_its_key_closed_over_a_restart() {
    let dir = ide_core::testing::Scratch::new("tabs-closed-key");
    let file = dir.path().join("server-state.json");
    let tabs = Tabs::default();
    tabs.keep_in(file.clone());
    tabs.list_for_test(Path::new("/w/app"), true);
    for (key, session) in [("k-1", 4), ("k-2", 5)] {
        let mut tab = agent_tab(key);
        tab.key = Some(key.into());
        tab.session = Some(session);
        tabs.insert(Path::new("/w/app"), tab, None).expect("kept");
    }
    tabs.close(|tab| tab.session == Some(4), &local());
    let after = Tabs::default();
    after.keep_in(file);
    let closed = after.kept().closed;
    assert_eq!(closed.keys().collect::<Vec<_>>(), ["k-1"]);
    assert_eq!(closed["k-1"].by, Some(local()));
}
