//! The server's agent and terminal tabs over a real socket (docs/phase-30.md, E436–E438): a client opens, renames,
//! moves, registers and closes them through the typed calls and hears each change.

use std::sync::mpsc;
use std::time::Duration;

use ide_server::{Client, Hub, SessionOutcome, TabChange, TabOpening};
use ide_wire::{Call, ClientKind, Content, Endpoint, Event, KnownTab, NewWorkspace, Reply, TabKind};

const WAIT: Duration = Duration::from_secs(10);

#[test]
fn a_client_keeps_the_tabs_through_the_server_and_hears_each_change() {
    let dir = ide_core::testing::Scratch::new("server-tabs");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    ide_server::serve(endpoint.listen().unwrap(), Hub::new("9.9.9", |_| {})).unwrap();
    let client = Client::connect(&endpoint, ClientKind::Mac, "1.0.0").unwrap();
    assert!(client.keeps_tabs());
    let (tell, changes) = mpsc::channel();
    client.on_event(move |event| {
        if let Some(Event::TabsChanged { workspace, revision }) = event {
            let _ = tell.send((workspace, revision));
        }
    });
    let folder = dir.path().join("app");
    std::fs::create_dir_all(&folder).unwrap();
    let new = NewWorkspace {
        folder,
        name: None,
        make_folder: false,
        trust: false,
    };
    let Reply::Workspace(workspace) = client.call(Call::CreateWorkspace(new), WAIT).unwrap() else {
        panic!("no workspace");
    };

    let opening = || TabOpening::Terminal { spec: None };
    let SessionOutcome::Answered(first) = client.open_tab("k-1", &workspace.id, opening(), Some("one"), None, WAIT)
    else {
        panic!("not opened");
    };
    assert!(
        !first.trusted && !first.runs(),
        "an untrusted folder starts nothing (E22)"
    );
    assert_eq!(changes.recv_timeout(WAIT).unwrap(), (workspace.id.clone(), 1));
    let SessionOutcome::Answered(again) = client.open_tab("k-1", &workspace.id, opening(), Some("one"), None, WAIT)
    else {
        panic!("not answered");
    };
    assert_eq!(again, first, "the same key opens no second tab");
    let SessionOutcome::Answered(second) = client.open_tab("k-2", &workspace.id, opening(), Some("two"), Some(0), WAIT)
    else {
        panic!("not opened");
    };
    assert_eq!(changes.recv_timeout(WAIT).unwrap().1, 2);

    let lists = client.tabs(Some(&workspace.id), WAIT).unwrap();
    let ids: Vec<&str> = lists[0].tabs.iter().map(|tab| tab.id.as_str()).collect();
    assert_eq!(ids, [second.id.as_str(), first.id.as_str()]);
    assert_eq!(
        client.rename_tab(&first.id, "Build", 1, WAIT).unwrap(),
        TabChange::Stale(2)
    );
    assert_eq!(client.rename_tab(&first.id, "Build", 2, WAIT).unwrap(), TabChange::Done);
    assert_eq!(client.move_tab(&first.id, 0, 3, WAIT).unwrap(), TabChange::Done);
    let known = KnownTab {
        workspace: workspace.id.clone(),
        kind: TabKind::Agent,
        title: "Claude".into(),
        agent: Some("claude".into()),
        conversation: Some("conv-1".into()),
        session: None,
        terminal: None,
        launch: None,
        opened_once: None,
    };
    let registered = client.register_tab(&known, WAIT).unwrap();
    assert_eq!(
        client.register_tab(&known, WAIT).unwrap(),
        registered,
        "registering twice adds one (R162)"
    );
    client.close_tab(&second.id, WAIT).unwrap();
    client.close_tab(&second.id, WAIT).unwrap();

    let lists = client.tabs(None, WAIT).unwrap();
    let shown: Vec<(&str, &str)> = lists[0]
        .tabs
        .iter()
        .map(|tab| (tab.id.as_str(), tab.title.as_str()))
        .collect();
    assert_eq!(
        shown,
        [(first.id.as_str(), "Build"), (registered.id.as_str(), "Claude")]
    );
    let last = lists[0].revision;
    let heard: Vec<u64> = std::iter::from_fn(|| changes.recv_timeout(WAIT).ok().map(|(_, revision)| revision))
        .take_while(|revision| *revision < last)
        .collect();
    assert_eq!(heard, [3, 4, 5], "renamed, moved, registered, then closed at {last}");
}

#[test]
fn a_mac_client_that_leaves_has_the_others_report_again() {
    let dir = ide_core::testing::Scratch::new("server-reports");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    ide_server::serve(endpoint.listen().unwrap(), Hub::new("9.9.9", |_| {})).unwrap();
    let stays = Client::connect(&endpoint, ClientKind::Mac, "1.0.0").unwrap();
    let (tell, asked) = mpsc::channel();
    let again = Event::Addon {
        addon: ide_wire::capability::WINDOW.to_owned(),
        event: Content::of(&ide_companion::wire::WindowEvent::ReportAgain).unwrap(),
    };
    stays.on_event(move |event| {
        if event.as_ref() == Some(&again) {
            let _ = tell.send(());
        }
    });
    drop(Client::connect(&endpoint, ClientKind::Phone, "1.0.0").unwrap());
    assert!(
        asked.recv_timeout(Duration::from_millis(300)).is_err(),
        "an iPhone reports nothing"
    );
    drop(Client::connect(&endpoint, ClientKind::Mac, "1.0.0").unwrap());
    asked.recv_timeout(WAIT).expect("asked to report");
}
