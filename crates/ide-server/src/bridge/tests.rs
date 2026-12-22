use std::path::Path;
use std::sync::Arc;

use crate::cloud::{Error, Found, Save};
use ide_cloud::{Priority, Value};
use ide_companion::{Backing, FIELD, Kind, RECORD_TYPE, Report, ReportedTab, ReportedWorkspace, Snapshot, Status};
use ide_core::testing::eventually;
use ide_wire::{ClientKind, Endpoint, Event};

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

/// The snapshot the direct way gives.
fn direct_snapshot(hub: &Hub) -> Snapshot {
    let call = Call::Addon {
        addon: PHONE.into(),
        call: Content::of(&PhoneCall::Snapshot).unwrap(),
    };
    match answer(hub, 9, call) {
        Reply::Answer(Some(shown)) => Snapshot::from_json(shown.text()).unwrap(),
        other => panic!("no snapshot: {other:?}"),
    }
}

/// Says what the windows of `client` show.
fn reported(client: &Client, report: Report) {
    assert_eq!(client.addon(WINDOW, &WindowCall::Report(report), WAIT), Ok(None));
}

#[test]
fn the_bridge_writes_one_device_record_whose_snapshot_the_direct_way_gives_too() {
    let hub = Hub::new("9.9.9", |_| {});
    hub.tabs().report(1, report(Backing::Client));
    let store = Kept::default();
    start(&hub, store.clone(), identity());
    let mut written: Vec<Save> = Vec::new();
    eventually(WAIT, "the device record", || {
        let saves = store.0.lock_ignoring_poison().clone();
        written = saves.into_iter().filter(|(kind, _, _)| kind == RECORD_TYPE).collect();
        !written.is_empty()
    });
    assert_eq!(written.len(), 1, "one record for the iPhone");
    let (_, name, fields) = &written[0];
    assert_eq!(name, "mac-abc.def.0");
    let Some((_, Value::Text(json))) = fields.iter().find(|(key, _)| key == FIELD) else {
        panic!("no snapshot field: {fields:?}");
    };
    let icloud = Snapshot::from_json(json).unwrap();
    let direct = direct_snapshot(&hub);
    assert_eq!(direct, icloud, "the direct way and iCloud show the same");
    assert_eq!(direct.workspaces[0].id, identity().ids().workspace(Path::new("/w/app")));
    assert_eq!(direct.sessions[0].id, identity().ids().client("local-7.1-2"));
    assert_eq!(
        phone(&hub, 9, PhoneCall::Bridge).unwrap().text(),
        "\"abc.def.0\"",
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
        if let Some(Event::Addon { event, .. }) = event
            && let Ok(PhoneEvent::Bridge { on: bridged }) = event.read()
        {
            kept.lock_ignoring_poison().push(bridged);
        }
    });
    let prefix = client.addon(PHONE, &PhoneCall::Bridge, WAIT).unwrap().unwrap();
    assert_eq!(
        prefix.read::<Option<String>>().unwrap(),
        None,
        "the app connects first and keeps writing"
    );
    reported(&client, report(Backing::Client));
    start(&hub, Kept::default(), identity());
    eventually(WAIT, "the app was told", || !heard.lock_ignoring_poison().is_empty());
    assert_eq!(
        *heard.lock_ignoring_poison(),
        [true],
        "told once, when the bridge took over"
    );
}

#[test]
fn without_a_bridge_the_app_keeps_writing() {
    let hub = Hub::new("9.9.9", |_| {});
    assert_eq!(phone(&hub, 1, PhoneCall::Bridge).unwrap().text(), "null");
}

#[test]
fn only_a_client_that_names_windows_reports_them() {
    let dir = ide_core::testing::Scratch::new("bridge-reports");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    crate::serve(endpoint.listen().unwrap(), Hub::new("9.9.9", |_| {})).unwrap();
    let unknown = ClientKind::Unknown(ide_core::unknown::Unknown::named("watch"));
    for kind in [ClientKind::Phone, ClientKind::Cli, unknown] {
        let client = Client::connect(&endpoint, kind.clone(), "1").unwrap();
        let refused = client.addon(WINDOW, &WindowCall::Report(report(Backing::Client)), WAIT);
        assert!(
            matches!(refused, Err(crate::AskError::Refused(_))),
            "{kind:?}: {refused:?}"
        );
    }
    let mac = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    reported(&mac, report(Backing::Client));
}

/// An action a client was asked to carry out, with the iPhone's command id.
type Asked = (Action, Option<String>);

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
    client.on_question(move |question| {
        if let Ok(PhoneEvent::Carry { action, command }) = question.call.read() {
            kept.lock_ignoring_poison().push((action, command));
            let answer = Content::of(&Forwarded {
                outcome: Outcome::Done,
                detail: None,
                asset: None,
                unclear: false,
            })
            .ok();
            if let Some(client) = replier.upgrade() {
                client.answer(&question, answer);
            }
        }
    });
    reported(&client, report(Backing::Client));
    let command = Command {
        id: "c1".into(),
        sent: crate::cloud::bridge::now_ms(),
        action: Action::Push {
            workspace: identity().ids().workspace(Path::new("/w/app")),
            head: "h".into(),
        },
    };
    let answered = carry_out_now(&hub, &command, Actor::of(actor::PHONE));
    assert_eq!(answered.outcome, Outcome::Done);
    let actions = heard.lock_ignoring_poison().clone();
    assert_eq!(actions[0].0.target(), "local-7.1", "the client's own id");
    assert_eq!(
        actions[0].1.as_deref(),
        Some("c1"),
        "the client ties its message to the iPhone's command"
    );
    assert_eq!(
        carry_out_now(&hub, &command, Actor::of(actor::PHONE)).outcome,
        Outcome::Done
    );
    assert_eq!(heard.lock_ignoring_poison().len(), 1, "the same command runs once");
    drop(client);
    eventually(WAIT, "the client left", || hub.client(1).is_none());
    let again = Command {
        id: "c2".into(),
        ..command
    };
    let refused = carry_out_now(&hub, &again, Actor::of(actor::PHONE));
    assert!(
        matches!(refused.outcome, Outcome::Refused(_)),
        "without the app nobody can push"
    );
}

/// A factory that runs for every folder with one order and keeps the order calls it heard.
#[derive(Default)]
struct OneOrder(Mutex<Vec<(std::path::PathBuf, crate::factory::OrderCall)>>);

impl crate::factory::Factory for OneOrder {
    fn call(&self, _: ide_leitstand::wire::Call, answer: crate::factory::Answer) {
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
    hub.tabs().report(1, reported);
    let factory = Arc::new(OneOrder::default());
    hub.set_factory(factory.clone());
    let snapshot = direct_snapshot(&hub);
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
    assert_eq!(
        carry_out_now(&hub, &command, Actor::of(actor::PHONE)).outcome,
        Outcome::Done
    );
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
    let snapshot = direct_snapshot(hub);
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
    hub.tabs().report(1, thread_report("t-sticky"));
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
    assert_eq!(
        carry_out_now(&hub, &closing, Actor::of(actor::PHONE)).outcome,
        Outcome::Done
    );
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
        phone(
            &again,
            9,
            PhoneCall::Thread {
                session: identity().ids().agent(number)
            }
        ),
        Err(t("Die Sitzung gibt es auf dem Server nicht mehr.").into()),
        "an id of the earlier run names no session"
    );
    let close = Command {
        id: "close-next".into(),
        sent: crate::cloud::bridge::now_ms(),
        action: Action::Close {
            session: identity().ids().agent(next),
        },
    };
    assert_eq!(
        carry_out_now(&again, &close, Actor::of(actor::PHONE)).outcome,
        Outcome::Done
    );
}

#[test]
fn a_tab_of_an_earlier_run_forgets_its_session() {
    let dir = ide_core::testing::Scratch::new("bridge-stale");
    let state = dir.path().join("server-state.json");
    let hub = Hub::new("9.9.9", |_| {});
    hub.keep_tabs(state.clone());
    let conversation = Backing::Agent("conv-1".into());
    let tab = crate::tabs::Tab::new(
        Kind::Agent,
        "Claude",
        conversation.clone(),
        Some("claude".into()),
        Some(7),
    );
    hub.tabs().opened(Path::new("/w/app"), tab);
    drop(hub);
    let again = Hub::new("9.9.9", |_| {});
    again.keep_tabs(state);
    let tabs = again.tabs().kept().workspaces[0].tabs.clone();
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].backing, conversation);
    assert_eq!(tabs[0].session, None);
}

#[test]
fn changes_faster_than_the_bridge_queue_one_wake_until_it_heard_it() {
    let companion = Companion::default();
    let (_, wakes) = companion.channel();
    for _ in 0..1000 {
        companion.changed();
    }
    assert!(matches!(wakes.try_recv(), Ok(Wake::Changed)));
    assert!(wakes.try_recv().is_err(), "a thousand changes, one wake");
    companion.change_heard();
    companion.changed();
    assert!(
        matches!(wakes.try_recv(), Ok(Wake::Changed)),
        "a change after the bridge heard wakes it again"
    );
}

#[test]
fn a_change_before_the_bridge_started_does_not_keep_its_first_wake_back() {
    let companion = Companion::default();
    companion.changed();
    let (_, wakes) = companion.channel();
    companion.changed();
    assert!(matches!(wakes.try_recv(), Ok(Wake::Changed)));
    let (_, later) = companion.channel();
    companion.changed();
    assert!(
        matches!(later.try_recv(), Ok(Wake::Changed)),
        "a bridge started again hears the next change"
    );
}

#[test]
fn a_server_without_a_factory_takes_the_users_ci_host_rules_from_a_mac_only() {
    let dir = ide_core::testing::Scratch::new("bridge-ci-rules");
    let endpoint = ide_wire::Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    crate::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
    let rules = |revision, entry: &str| ide_ci::wire::Call::HostRules {
        revision,
        entries: vec![entry.to_owned()],
    };
    let mac = crate::Client::connect(&endpoint, ide_wire::ClientKind::Mac, "1").unwrap();
    assert!(!mac.can(ide_wire::capability::ORDERS));
    let sent = mac.addon(CI, &rules(2, "forgejo=forgejo@code.example.com"), WAIT);
    assert_eq!(sent, Ok(None));
    let phone = crate::Client::connect(&endpoint, ide_wire::ClientKind::Phone, "1").unwrap();
    assert!(
        phone
            .addon(CI, &rules(3, "forgejo=forgejo@elsewhere.example"), WAIT)
            .is_err()
    );
    let known: Vec<String> = hub.ci_hosts().rules().iter().map(ide_ci::HostRule::entry).collect();
    assert_eq!(known, ["forgejo=forgejo@code.example.com"]);
}
