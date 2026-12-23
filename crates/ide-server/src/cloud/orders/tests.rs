use std::path::Path;
use std::sync::{Arc, Mutex};

use ide_companion::{Detail, Kind, OrderAct, Report, ReportedWorkspace, Status, TextTail};
use ide_core::LockIgnoringPoison;

use super::*;
use crate::Hub;
use crate::factory::Factory;

const LOCAL: &str = "/w/app";
const LOOSE: &str = "/w/loose";
const COPY: &str = "/w/copy";
const UNKNOWN: &str = "/w/unknown";
const WHY: &str = "The sandbox does not run here.";

/// A factory that runs for every folder, answers each order call with what it is told and keeps the calls it heard.
#[derive(Default)]
struct Scripted {
    answer: Mutex<Option<OrderAnswer>>,
    heard: Mutex<Vec<(PathBuf, OrderCall)>>,
}

impl Scripted {
    fn answering(answer: Option<OrderAnswer>) -> Arc<Scripted> {
        Arc::new(Scripted {
            answer: Mutex::new(answer),
            heard: Mutex::default(),
        })
    }

    fn answer(&self, answer: Option<OrderAnswer>) {
        *self.answer.lock_ignoring_poison() = answer;
    }

    fn heard(&self) -> Vec<(PathBuf, OrderCall)> {
        self.heard.lock_ignoring_poison().clone()
    }
}

impl Factory for Scripted {
    fn call(&self, _: ide_leitstand::wire::Call, answer: crate::factory::Answer) {
        answer(None);
    }

    fn client_left(&self, _: u64) {}

    fn orders(&self, root: PathBuf, call: OrderCall, answer: Box<dyn FnOnce(Option<OrderAnswer>) + Send>) {
        self.heard.lock_ignoring_poison().push((root, call));
        answer(self.answer.lock_ignoring_poison().clone());
    }
}

fn ids() -> Ids {
    Ids { prefix: "p".into() }
}

fn id(folder: impl AsRef<Path>) -> String {
    ids().workspace(folder.as_ref())
}

fn workspace(folder: &str, trusted: bool, remote: Option<&str>) -> Workspace {
    Workspace {
        folder: folder.into(),
        trusted,
        remote: remote.map(Into::into),
        ..Workspace::default()
    }
}

fn reported(folder: impl AsRef<Path>, trusted: bool, remote: Option<&str>) -> ReportedWorkspace {
    let folder = folder.as_ref().to_path_buf();
    ReportedWorkspace {
        client: format!("local-{}", folder.display()),
        name: "work".into(),
        folder,
        trusted,
        remote: remote.map(Into::into),
        ..ReportedWorkspace::default()
    }
}

/// A hub whose Mac client reported the local, the untrusted and the remote workspace.
fn hub() -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    let report = Report {
        workspaces: vec![
            reported(LOCAL, true, None),
            reported(LOOSE, false, None),
            reported(COPY, true, Some("build-box")),
            reported(ide_core::home(), true, None),
        ],
        companion: true,
        accounts: None,
    };
    hub.tabs().report(1, report);
    hub
}

fn order_session(folder: &str) -> String {
    format!("{}-order-o-1", id(folder))
}

/// Every action about an existing order, of the order `session`.
fn order_actions(session: &str) -> [Action; 3] {
    [
        Action::Order {
            session: session.to_owned(),
            act: OrderAct::Comment("Use semicolons.".into()),
        },
        Action::Fetch(Want::Order {
            session: session.to_owned(),
        }),
        Action::Fetch(Want::OrderDiff {
            session: session.to_owned(),
            file: "src/export.rs".into(),
        }),
    ]
}

fn new_order(folder: impl AsRef<Path>) -> Action {
    Action::NewOrder {
        workspace: id(folder),
        text: "CSV export\nAs a file".into(),
    }
}

#[test]
fn the_orders_of_a_trusted_local_folder_come_from_the_factory() {
    let hub = Hub::new("9.9.9", |_| {});
    let session = Session {
        id: "p-w1-order-o-1".into(),
        workspace: "p-w1".into(),
        kind: Kind::Order,
        title: "CSV export".into(),
        detail: "planning".into(),
        status: Status::Running,
        agent: None,
        finished: 0,
        thread: None,
        command: None,
        tab: None,
    };
    let local = workspace(LOCAL, true, None);
    assert_eq!(
        sessions(&hub, &local, "p-w1"),
        None,
        "a server without a factory has no orders"
    );
    let factory = Scripted::answering(Some(OrderAnswer::Sessions(vec![session.clone()])));
    hub.set_factory(factory.clone());
    assert_eq!(sessions(&hub, &local, "p-w1"), Some(vec![session]));
    assert_eq!(sessions(&hub, &workspace(LOOSE, false, None), "p-w2"), None);
    assert_eq!(sessions(&hub, &workspace(COPY, true, Some("box")), "p-w3"), None);
    assert_eq!(
        factory.heard(),
        [(
            PathBuf::from(LOCAL),
            OrderCall::Sessions {
                workspace: "p-w1".into()
            }
        )],
        "only the trusted folder of this machine is asked"
    );
    factory.answer(Some(OrderAnswer::Done));
    assert_eq!(
        sessions(&hub, &local, "p-w1"),
        None,
        "an answer without sessions lists none"
    );
}

#[test]
fn new_orders_are_offered_where_the_factory_runs_or_says_why_it_does_not() {
    let local = workspace(LOCAL, true, None);
    let hub = Hub::new("9.9.9", |_| {});
    assert!(!offered(&hub, &local), "without a factory a client offers them");
    hub.factory_off(WHY);
    assert!(offered(&hub, &local));
    assert!(!offered(&hub, &workspace(LOOSE, false, None)));
    assert!(!offered(&hub, &workspace(COPY, true, Some("box"))));
    let running = Hub::new("9.9.9", |_| {});
    running.set_factory(Scripted::answering(None));
    assert!(offered(&running, &local));
}

#[test]
fn without_a_factory_only_a_new_order_in_a_folder_that_takes_orders_hears_why() {
    let hub = hub();
    assert_eq!(
        carry_out(&hub, &ids(), &new_order(LOCAL)),
        None,
        "a server that gave no reason leaves the order to a client"
    );
    hub.factory_off(WHY);
    assert_eq!(carry_out(&hub, &ids(), &new_order(LOCAL)), Some(refused(WHY)));
    assert_eq!(carry_out(&hub, &ids(), &new_order(LOOSE)), None);
    assert_eq!(carry_out(&hub, &ids(), &new_order(COPY)), None);
    assert_eq!(carry_out(&hub, &ids(), &new_order(UNKNOWN)), None);
    for action in order_actions(&order_session(LOCAL)) {
        assert_eq!(carry_out(&hub, &ids(), &action), None, "{action:?}");
    }
}

#[test]
fn order_commands_reach_the_factory_of_the_orders_folder_under_its_workspace_id() {
    let hub = hub();
    let factory = Scripted::answering(Some(OrderAnswer::Done));
    hub.set_factory(factory.clone());
    let session = order_session(LOCAL);
    for action in order_actions(&session) {
        assert_eq!(carry_out(&hub, &ids(), &action), Some(Handled::Done), "{action:?}");
    }
    let workspace = id(LOCAL);
    let root = PathBuf::from(LOCAL);
    assert_eq!(
        factory.heard(),
        [
            (
                root.clone(),
                OrderCall::Act {
                    workspace: workspace.clone(),
                    session: session.clone(),
                    act: OrderAct::Comment("Use semicolons.".into()),
                }
            ),
            (
                root.clone(),
                OrderCall::View {
                    workspace: workspace.clone(),
                    session: session.clone(),
                }
            ),
            (
                root,
                OrderCall::Diff {
                    workspace,
                    session,
                    file: "src/export.rs".into(),
                }
            ),
        ]
    );
}

#[test]
fn the_factorys_answer_becomes_the_commands_outcome() {
    let hub = hub();
    let factory = Scripted::answering(None);
    hub.set_factory(factory.clone());
    let detail = Detail::Text(TextTail::of("CSV export", vec!["planning".into()], 10));
    let not_running = refused(t("Die Software Factory läuft für diesen Ordner nicht."));
    let view = Action::Fetch(Want::Order {
        session: order_session(LOCAL),
    });
    let outcomes = [
        (
            Some(OrderAnswer::Detail(Box::new(detail.clone()))),
            Handled::Detail(detail),
        ),
        (
            Some(OrderAnswer::Refused("The order is busy.".into())),
            Handled::Refused("The order is busy.".into()),
        ),
        (Some(OrderAnswer::Sessions(Vec::new())), not_running.clone()),
        (None, not_running),
    ];
    for (answer, outcome) in outcomes {
        factory.answer(answer.clone());
        assert_eq!(carry_out(&hub, &ids(), &view), Some(outcome), "{answer:?}");
    }
}

#[test]
fn a_factory_that_answers_late_leaves_open_whether_a_change_happened() {
    let hub = hub();
    hub.set_factory(Scripted::answering(Some(OrderAnswer::Late)));
    let [change, read, _] = order_actions(&order_session(LOCAL));
    assert_eq!(carry_out(&hub, &ids(), &change), Some(unknown()));
    assert_eq!(carry_out(&hub, &ids(), &new_order(LOCAL)), Some(unknown()));
    assert_ne!(
        carry_out(&hub, &ids(), &read),
        Some(unknown()),
        "a read changed nothing"
    );
}

#[test]
fn a_command_for_an_order_of_no_trusted_local_folder_finds_it_gone() {
    let hub = hub();
    let factory = Scripted::answering(Some(OrderAnswer::Done));
    hub.set_factory(factory.clone());
    for folder in [UNKNOWN, LOOSE, COPY] {
        for action in order_actions(&order_session(folder)) {
            assert_eq!(carry_out(&hub, &ids(), &action), Some(gone()), "{action:?}");
        }
    }
    assert!(factory.heard().is_empty());
}

#[test]
fn a_new_order_starts_only_in_a_trusted_project_folder_of_this_machine() {
    let hub = hub();
    let factory = Scripted::answering(Some(OrderAnswer::Done));
    hub.set_factory(factory.clone());
    assert_eq!(carry_out(&hub, &ids(), &new_order(LOCAL)), Some(Handled::Done));
    assert_eq!(carry_out(&hub, &ids(), &new_order(LOOSE)), Some(refused(not_trusted())));
    assert_eq!(
        carry_out(&hub, &ids(), &new_order(COPY)),
        None,
        "the Mac it runs on starts it"
    );
    assert_eq!(carry_out(&hub, &ids(), &new_order(UNKNOWN)), None);
    assert_eq!(
        carry_out(&hub, &ids(), &new_order(ide_core::home())),
        Some(refused(&home_refused()))
    );
    assert!(home_refused().contains(t("Die Software Factory arbeitet nicht im ganzen Home-Ordner")));
    assert_eq!(
        factory.heard(),
        [(PathBuf::from(LOCAL), OrderCall::New("CSV export\nAs a file".into()))]
    );
    let other = Action::Fetch(Want::Ci { workspace: id(LOCAL) });
    assert_eq!(carry_out(&hub, &ids(), &other), None, "CI is not about orders");
}
