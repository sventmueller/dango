use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use crate::cloud::{Error, Found, Save};
use ide_cloud::{Priority, Value};
use ide_companion::{Backing, FIELD, Kind, RECORD_TYPE, ReportedTab, ReportedWorkspace, Snapshot, Status};
use ide_wire::{Endpoint, Event};

use super::*;
use crate::Client;

const WAIT: Duration = Duration::from_secs(10);

/// A store that takes every save and finds nothing.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<Save>>>);

impl crate::cloud::Store for Kept {
    fn ready(&self) -> bool {
        true
    }
    fn query(&self, _: Priority, _: &str, _: &[&str]) -> Result<Vec<Found>, Error> {
        Ok(Vec::new())
    }
    fn lookup(&self, _: Priority, _: &[String], _: &[&str]) -> Result<Vec<Found>, Error> {
        Ok(Vec::new())
    }
    fn save_all(&self, _: Priority, records: &[Save]) -> Result<(), Error> {
        self.0.lock_ignoring_poison().extend(records.iter().cloned());
        Ok(())
    }
    fn delete_all(&self, _: Priority, _: &[String]) -> Result<(), Error> {
        Ok(())
    }
}

fn identity() -> Identity {
    Identity {
        prefix: "abc.def.0".into(),
        name: "Studio".into(),
        device: Device::Mac,
    }
}

fn report(tab: Backing) -> Report {
    Report {
        workspaces: vec![ReportedWorkspace {
            client: "local-7.1".into(),
            folder: "/w/app".into(),
            name: "app".into(),
            path: "~/app".into(),
            trusted: true,
            tabs: vec![ReportedTab {
                client: "local-7.1-2".into(),
                kind: Kind::Order,
                title: "Order".into(),
                detail: "planning".into(),
                status: Status::Running,
                agent: None,
                finished: 0,
                backing: tab,
                thread: None,
                modes: Vec::new(),
                command: None,
                tab: None,
            }],
            ..ReportedWorkspace::default()
        }],
        companion: true,
        accounts: None,
    }
}

fn snapshot_of(reply: Reply) -> Snapshot {
    match reply {
        Reply::Companion(json) => Snapshot::from_json(&json).unwrap(),
        other => panic!("no snapshot: {other:?}"),
    }
}

#[test]
fn the_bridge_writes_one_device_record_whose_snapshot_the_direct_way_gives_too() {
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs()
        .report(1, ide_wire::SESSIONS_PROTOCOL, report(Backing::Client));
    let store = Kept::default();
    start(&hub, store.clone(), identity());
    let deadline = Instant::now() + WAIT;
    let written = loop {
        let saves = store.0.lock_ignoring_poison().clone();
        let records: Vec<Save> = saves.into_iter().filter(|(kind, _, _)| kind == RECORD_TYPE).collect();
        if !records.is_empty() || Instant::now() > deadline {
            break records;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(written.len(), 1, "one record for the iPhone");
    let (_, name, fields) = &written[0];
    assert_eq!(name, "mac-abc.def.0");
    let Some((_, Value::Text(json))) = fields.iter().find(|(key, _)| key == FIELD) else {
        panic!("no snapshot field: {fields:?}");
    };
    let icloud = Snapshot::from_json(json).unwrap();
    let direct = snapshot_of(answer(&hub, 9, Some(ClientKind::Phone), Call::CompanionSnapshot));
    assert_eq!(direct, icloud, "the direct way and iCloud show the same");
    assert_eq!(direct.workspaces[0].id, identity().ids().workspace(Path::new("/w/app")));
    assert_eq!(direct.sessions[0].id, identity().ids().client("local-7.1-2"));
    assert_eq!(
        answer(&hub, 9, Some(ClientKind::Mac), Call::CompanionBridge),
        Reply::Companion("\"abc.def.0\"".into()),
        "the app hears that the server writes, and stops writing itself"
    );
}

#[test]
fn an_app_that_connected_before_the_bridge_started_hears_that_it_writes_now() {
    let dir = ide_core::testing::Scratch::new("bridge-started");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    crate::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let heard: Arc<Mutex<Vec<bool>>> = Arc::default();
    let kept = Arc::clone(&heard);
    client.on_event(move |event| {
        if let Some(Event::CompanionBridge(bridged)) = event {
            kept.lock_ignoring_poison().push(bridged);
        }
    });
    assert_eq!(
        client.call(Call::CompanionBridge, WAIT).unwrap(),
        Reply::Companion("null".into()),
        "the app connects first and keeps writing"
    );
    let reported = client.call(Call::ReportWorkspaces(to_json(&report(Backing::Client))), WAIT);
    assert_eq!(reported.unwrap(), Reply::Companion("[]".into()));
    start(&hub, Kept::default(), identity());
    let deadline = Instant::now() + WAIT;
    while heard.lock_ignoring_poison().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        *heard.lock_ignoring_poison(),
        [true],
        "told once, when the bridge took over"
    );
}

#[test]
fn without_a_bridge_the_app_keeps_writing() {
    let hub = Hub::new("9.9.9", |_| {});
    assert_eq!(
        answer(&hub, 1, Some(ClientKind::Mac), Call::CompanionBridge),
        Reply::Companion("null".into())
    );
}

#[test]
fn only_a_mac_client_reports_its_windows() {
    let hub = Hub::new("9.9.9", |_| {});
    let json = to_json(&report(Backing::Client));
    assert!(matches!(
        answer(&hub, 1, Some(ClientKind::Phone), Call::ReportWorkspaces(json.clone())),
        Reply::Refused { .. }
    ));
    assert_eq!(
        answer(&hub, 1, Some(ClientKind::Mac), Call::ReportWorkspaces(json)),
        Reply::Companion("[]".into())
    );
}

/// An action a client was asked to carry out, with the iPhone's command id.
type Asked = (String, Option<String>);

#[test]
fn what_only_the_mac_can_do_goes_to_the_client_with_its_ids() {
    let dir = ide_core::testing::Scratch::new("bridge-forward");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    hub.set_companion_identity(identity());
    crate::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let client = Arc::new(Client::connect(&endpoint, ClientKind::Mac, "1").unwrap());
    let heard: Arc<Mutex<Vec<Asked>>> = Arc::default();
    let (replier, kept) = (Arc::downgrade(&client), Arc::clone(&heard));
    client.on_event(move |event| {
        if let Some(Event::CompanionAsk { id, action, command }) = event {
            kept.lock_ignoring_poison().push((action, command));
            let replier = replier.clone();
            std::thread::spawn(move || {
                let answer = to_json(&Forwarded {
                    outcome: Outcome::Done,
                    detail: None,
                    asset: None,
                    unclear: false,
                });
                if let Some(client) = replier.upgrade() {
                    let _ = client.call(
                        Call::Answer {
                            id,
                            answer: Some(answer),
                        },
                        WAIT,
                    );
                }
            });
        }
    });
    let reported = client.call(Call::ReportWorkspaces(to_json(&report(Backing::Client))), WAIT);
    assert_eq!(reported.unwrap(), Reply::Companion("[]".into()));
    let command = Command {
        id: "c1".into(),
        sent: crate::cloud::bridge::now_ms(),
        action: Action::Push {
            workspace: identity().ids().workspace(Path::new("/w/app")),
            head: "h".into(),
        },
    };
    let answered = carry_out_now(&hub, &command);
    assert_eq!(answered.outcome, Outcome::Done);
    let actions = heard.lock_ignoring_poison().clone();
    let action: Action = from_json(&actions[0].0).unwrap();
    assert_eq!(action.target(), "local-7.1", "the client's own id");
    assert_eq!(
        actions[0].1.as_deref(),
        Some("c1"),
        "the client ties its message to the iPhone's command"
    );
    assert_eq!(carry_out_now(&hub, &command).outcome, Outcome::Done);
    assert_eq!(heard.lock_ignoring_poison().len(), 1, "the same command runs once");
    drop(client);
    let deadline = Instant::now() + WAIT;
    while hub.client(1).is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let again = Command {
        id: "c2".into(),
        ..command
    };
    let refused = carry_out_now(&hub, &again);
    assert!(
        matches!(refused.outcome, Outcome::Refused(_)),
        "without the app nobody can push"
    );
}

/// A factory that runs for every folder with one order and keeps the order calls it heard.
#[derive(Default)]
struct OneOrder(Mutex<Vec<(std::path::PathBuf, crate::factory::OrderCall)>>);

impl crate::factory::Factory for OneOrder {
    fn call(&self, _: u64, _: String, answer: Box<dyn FnOnce(Option<String>) + Send>) {
        answer(None);
    }

    fn client_left(&self, _: u64) {}

    fn orders(
        &self,
        root: std::path::PathBuf,
        call: crate::factory::OrderCall,
        answer: Box<dyn FnOnce(Option<crate::factory::OrderAnswer>) + Send>,
    ) {
        use crate::factory::{OrderAnswer, OrderCall};
        let answered = match &call {
            OrderCall::Sessions { workspace } => OrderAnswer::Sessions(vec![ide_companion::Session {
                id: format!("{workspace}-order-o-1"),
                workspace: workspace.clone(),
                kind: Kind::Order,
                title: "CSV export".into(),
                detail: "Bau · läuft".into(),
                status: Status::Running,
                agent: None,
                finished: 0,
                thread: None,
                command: None,
                tab: None,
            }]),
            _ => OrderAnswer::Done,
        };
        self.0.lock_ignoring_poison().push((root, call));
        answer(Some(answered));
    }
}

#[test]
fn the_server_shows_the_factorys_orders_and_hands_it_their_commands() {
    let hub = Hub::new("9.9.9", |_| {});
    hub.set_companion_identity(identity());
    let mut reported = report(Backing::Client);
    reported.workspaces[0].tabs.clear();
    hub.tabs().report(1, ide_wire::SESSIONS_PROTOCOL, reported);
    let factory = Arc::new(OneOrder::default());
    hub.set_factory(factory.clone());
    let snapshot = snapshot_of(answer(&hub, 9, Some(ClientKind::Phone), Call::CompanionSnapshot));
    let workspace = identity().ids().workspace(Path::new("/w/app"));
    assert!(snapshot.workspaces[0].orders, "the workspace takes orders");
    let order = format!("{workspace}-order-o-1");
    assert_eq!(
        snapshot
            .sessions
            .iter()
            .map(|s| (s.id.as_str(), s.kind))
            .collect::<Vec<_>>(),
        [(order.as_str(), Kind::Order)]
    );
    let command = Command {
        id: "c1".into(),
        sent: crate::cloud::bridge::now_ms(),
        action: Action::Order {
            session: order.clone(),
            act: ide_companion::OrderAct::Approve,
        },
    };
    assert_eq!(carry_out_now(&hub, &command).outcome, Outcome::Done);
    let heard = factory.0.lock_ignoring_poison().clone();
    assert_eq!(
        heard.last(),
        Some(&(
            "/w/app".into(),
            crate::factory::OrderCall::Act {
                workspace,
                session: order,
                act: ide_companion::OrderAct::Approve,
            }
        )),
        "the approval reaches the factory of the order's folder"
    );
}

#[test]
fn without_a_factory_an_order_command_is_not_the_servers() {
    let hub = Hub::new("9.9.9", |_| {});
    hub.set_companion_identity(identity());
    let ids = identity().ids();
    let action = Action::Order {
        session: format!("{}-order-o-1", ids.workspace(Path::new("/w/app"))),
        act: ide_companion::OrderAct::Approve,
    };
    assert_eq!(crate::cloud::orders::carry_out(&hub, &ids, &action), None);
}

#[test]
fn a_preview_answered_directly_carries_its_file_inline() {
    use base64::Engine;
    let folder = ide_core::testing::Scratch::new("server-direct-preview");
    let file = folder.path().join("heft.pdf");
    std::fs::write(&file, b"%PDF-1.7\x00\xff").unwrap();
    let preview = ide_companion::FilePreview {
        path: "heft.pdf".into(),
        size: 11,
        ..Default::default()
    };
    let answered = answered(Handled::DetailAsset(Detail::Preview(preview), file.clone()));
    assert_eq!(answered.outcome, Outcome::Done);
    let asset = base64::engine::general_purpose::STANDARD.decode(answered.asset.unwrap());
    assert_eq!(asset.unwrap(), std::fs::read(&file).unwrap());
    let gone = answered_gone(folder.path().join("missing.pdf"));
    assert!(
        matches!(gone.outcome, Outcome::Refused(_)),
        "a file that went is refused"
    );
}

fn answered_gone(file: std::path::PathBuf) -> Answered {
    answered(Handled::DetailAsset(Detail::Preview(Default::default()), file))
}

fn thread_report(thread: &str) -> Report {
    let mut report = report(Backing::Client);
    let tab = &mut report.workspaces[0].tabs[0];
    tab.kind = Kind::Agent;
    tab.agent = Some("claude".into());
    tab.thread = Some(thread.into());
    report
}

fn shown_ids(hub: &Hub) -> Vec<String> {
    let snapshot = snapshot_of(answer(hub, 9, Some(ClientKind::Phone), Call::CompanionSnapshot));
    snapshot.sessions.into_iter().map(|session| session.id).collect()
}

/// A Claude stand-in in `dir` whose session fills the thread `thread`.
fn launch_of(dir: &Path, thread: &str) -> ide_session::PortableLaunch {
    let mut launch = crate::cloud::snapshot::tests::claude_stand_in(dir);
    launch.thread = Some(ide_thread::Thread::new(
        ide_thread::ThreadId::from(thread),
        "claude",
        dir,
    ));
    launch
}

#[test]
fn a_new_thread_keeps_its_id_once_its_session_runs_and_an_old_run_s_id_names_nothing() {
    use crate::cloud::snapshot::tests::start_launch;
    let dir = ide_core::testing::Scratch::new("bridge-sticky");
    let state = dir.path().join("server-state.json");
    let hub = Hub::new("9.9.9", |_| {});
    hub.keep_tabs(state.clone());
    hub.set_companion_identity(identity());
    hub.tabs()
        .report(1, ide_wire::SESSIONS_PROTOCOL, thread_report("t-sticky"));
    let first = identity().ids().client("local-7.1-2");
    assert_eq!(
        shown_ids(&hub),
        std::slice::from_ref(&first),
        "the tab before its session runs"
    );
    let number = start_launch(&hub, &launch_of(dir.path(), "t-sticky"));
    assert_eq!(
        shown_ids(&hub),
        std::slice::from_ref(&first),
        "the same id once it runs"
    );
    let Some(json) = thread(&hub, &first) else {
        panic!("the earlier id reads the running session");
    };
    let view: ThreadView = from_json(&json).unwrap();
    assert_eq!(view.session, first);
    assert!(thread(&hub, &identity().ids().agent(number)).is_some());
    let close = Action::Close {
        session: identity().ids().agent(number),
    };
    hub.tabs().client_gone(1);
    let closing = Command {
        id: "close".into(),
        sent: crate::cloud::bridge::now_ms(),
        action: close,
    };
    assert_eq!(carry_out_now(&hub, &closing).outcome, Outcome::Done);
    drop(hub);

    let again = Hub::new("9.9.9", |_| {});
    again.keep_tabs(state);
    again.set_companion_identity(identity());
    let next = start_launch(&again, &launch_of(dir.path(), "t-next"));
    assert!(
        next > number,
        "a new run numbers after the last ({next} after {number})"
    );
    assert_eq!(
        answer(
            &again,
            9,
            Some(ClientKind::Phone),
            Call::CompanionThread {
                session: identity().ids().agent(number)
            }
        ),
        refused(t("Die Sitzung gibt es auf dem Server nicht mehr.")),
        "an id of the earlier run names no session"
    );
    let close = Command {
        id: "close-next".into(),
        sent: crate::cloud::bridge::now_ms(),
        action: Action::Close {
            session: identity().ids().agent(next),
        },
    };
    assert_eq!(carry_out_now(&again, &close).outcome, Outcome::Done);
}

#[test]
fn a_pending_tab_of_an_earlier_run_forgets_its_session() {
    let dir = ide_core::testing::Scratch::new("bridge-stale");
    let state = dir.path().join("server-state.json");
    let hub = Hub::new("9.9.9", |_| {});
    hub.keep_tabs(state.clone());
    let pending = |backing: Backing, session| {
        crate::tabs::Tab::pending(Kind::Agent, "Claude", backing, Some("claude".into()), Some(session))
    };
    hub.tabs()
        .opened(Path::new("/w/app"), pending(Backing::Agent("conv-1".into()), 7));
    hub.tabs()
        .opened(Path::new("/w/app"), pending(Backing::Agent(String::new()), 8));
    drop(hub);
    let again = Hub::new("9.9.9", |_| {});
    again.keep_tabs(state);
    let tabs = again.tabs().kept().workspaces[0].tabs.clone();
    assert_eq!(tabs.len(), 1, "one that never named its conversation cannot come back");
    assert_eq!(tabs[0].backing, Backing::Agent("conv-1".into()));
    assert_eq!(tabs[0].session, None);
}
