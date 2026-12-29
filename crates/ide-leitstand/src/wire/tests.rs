use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_factory::workflow::{GateSandbox, UserDefaults};
use ide_factory::{OrderId, Refusal};

use super::*;
use crate::Leitstand;
use crate::api::Command;
use crate::model::draft::{Draft, KeptFile};

fn once() -> String {
    "c".into()
}

/// A host of a runtime no app bound, for what answers without starting work.
struct Unbound(Leitstand);

impl crate::Host for Unbound {
    fn leitstand(&self) -> &Leitstand {
        &self.0
    }
}

impl crate::WindowsHost for Unbound {
    fn shows(&self, _root: &Path) -> bool {
        true
    }
    fn refresh_activity(&self, _root: &Path) {}
    fn notify(&self, _root: &Path, _order: &OrderId, _title: String, _body: &str) {}
}

impl crate::ViewsHost for Unbound {
    fn session_fed(&self, _id: ide_session::SessionId) {}
    fn draft_started(&self, _root: &Path, _draft: &str, _outcome: Result<OrderId, Vec<String>>) {}
}

impl crate::SleepHost for Unbound {
    fn watch_sleep(&self, _changed: Box<dyn Fn(bool)>) -> Box<dyn std::any::Any> {
        Box::new(())
    }
}

#[test]
fn the_server_takes_the_newest_defaults_and_answers_for_folders_it_does_not_run() {
    let host = Rc::new(Unbound(Leitstand::default()));
    let served = Served::default();
    let answer = |call| served.answer(&*host, call);
    let newer = UserDefaults::default();
    assert_eq!(
        answer(Call::Settings {
            revision: 5,
            defaults: newer.clone()
        }),
        5
    );
    assert_eq!(
        answer(Call::Settings {
            revision: 4,
            defaults: newer.clone()
        }),
        5,
        "an older revision is ignored"
    );
    assert_eq!(
        host.0.defaults(),
        newer,
        "the runtime reads the sent defaults, not the settings file"
    );
    let root = PathBuf::from("/no/such/folder");
    assert_eq!(answer(Call::Has(root.clone())), false);
    assert_eq!(answer(Call::Panel(root.clone())), serde_json::Value::Null);
    let refused: Vec<Refusal> = serde_json::from_value(answer(Call::Command {
        root: root.clone(),
        command: Command::Abort(OrderId("o-1".into())),
        once: once(),
    }))
    .unwrap();
    assert!(
        refused.is_empty(),
        "a folder without a factory refuses nothing it holds"
    );
    served.client_left(&host.0, 1);
    assert_eq!(answer(Call::Running), serde_json::json!([]));
}

#[test]
fn a_handle_call_on_a_session_the_registry_lacks_answers_none() {
    let heard = std::sync::Arc::new(std::sync::Mutex::new(None));
    let kept = std::sync::Arc::clone(&heard);
    Served::default().handle(
        &Leitstand::default(),
        3,
        ide_session::HandleCall::IsReady,
        Box::new(move |value| *kept.lock().unwrap() = Some(value)),
    );
    assert_eq!(*heard.lock().unwrap(), Some(None));
}

#[test]
fn every_read_of_a_folder_the_server_does_not_run_answers_empty() {
    use serde_json::{Value, json};
    let host = Unbound(Leitstand::default());
    let served = Served::default();
    let answer = |call| served.answer(&host, call);
    let root = PathBuf::from("/no/such/folder");
    let order = OrderId("o-1".into());
    for call in [
        Call::Board(root.clone()),
        Call::Fleet(root.clone()),
        Call::Metrics(root.clone()),
        Call::Detail {
            root: root.clone(),
            order: order.clone(),
        },
        Call::Spec {
            root: root.clone(),
            order: order.clone(),
        },
        Call::Worktree {
            root: root.clone(),
            order: order.clone(),
        },
        Call::OrderSession {
            root: root.clone(),
            order: order.clone(),
        },
        Call::CheckIssue {
            root: root.clone(),
            order: order.clone(),
        },
        Call::StopTurn {
            key: ide_factory::SessionKey("k-1".into()),
            once: once(),
        },
        Call::Setup(root.clone()),
        Call::KeepFile {
            root: root.clone(),
            draft: "d-1".into(),
            file: KeptFile::Picture {
                name: "a.png".into(),
                data: vec![1],
            },
        },
        Call::SaveDraft {
            root: root.clone(),
            draft: Draft::new("d-1", 1),
        },
        Call::DiscardDraft {
            root: root.clone(),
            draft: "d-1".into(),
        },
        Call::ChooseSetup {
            root: root.clone(),
            runs: vec!["make".into()],
            copied: vec![true],
            sandbox: GateSandbox::Relaxed,
        },
        Call::ConfirmSetup(root.clone()),
        Call::ReloadRules(root.clone()),
        Call::Drafts(root.clone()),
        Call::OrderStates {
            root: root.clone(),
            orders: vec![order.clone()],
        },
    ] {
        let name = format!("{call:?}");
        assert_eq!(answer(call), Value::Null, "{name}");
    }
    for call in [
        Call::ReviewFiles {
            root: root.clone(),
            order: order.clone(),
        },
        Call::Activity(root.clone()),
        Call::Recurring(root.clone()),
    ] {
        let name = format!("{call:?}");
        assert_eq!(answer(call), json!([]), "{name}");
    }
    assert_eq!(answer(Call::WorkingIn(root.clone())), json!(false));
    let notices: Notices = serde_json::from_value(answer(Call::Notices(root.clone()))).unwrap();
    assert_eq!(notices, Notices::default());
    let Ordered(refused) = serde_json::from_value(answer(Call::New {
        root: root.clone(),
        order: Box::default(),
        once: once(),
    }))
    .unwrap();
    assert_eq!(refused, Err(not_now()), "a new order needs a runtime for its folder");
    let continued: Vec<Refusal> = serde_json::from_value(answer(Call::Command {
        root: root.clone(),
        command: Command::Continue(order),
        once: once(),
    }))
    .unwrap();
    assert!(continued.is_empty());
    let draft = answer(Call::DraftId(root.clone()));
    assert!(draft.as_str().is_some_and(|id| id.starts_with("d-")), "{draft}");
    assert!(answer(Call::DraftContext(root)).is_object());
}

#[test]
fn a_session_the_registry_lacks_answers_none_and_its_client_leaves_without_followers() {
    let host = Unbound(Leitstand::default());
    let served = Served::default();
    let subscriber: ide_session::SubscriberId = serde_json::from_value(serde_json::json!(4)).unwrap();
    let close = ide_session::Command::Close {
        subscriber,
        generation: 1,
    };
    let by = ide_thread::actor::Actor::of(ide_thread::actor::SERVER);
    assert!(served.command(&host.0, (3, &by), 9, close).is_none());
    served.end(&host.0, 9);
    served.client_left(&host.0, 3);
    assert_eq!(served.answer(&host, Call::Running), serde_json::json!([]));
}

#[test]
fn a_command_refused_twice_is_refused_twice_and_one_carried_out_clears_it() {
    let leitstand = Leitstand::default();
    let root = PathBuf::from("/refusing");
    let folder = crate::state::Folder::empty(root.join("kept"));
    leitstand.folders.borrow_mut().insert(root.clone(), folder);
    let host = Unbound(leitstand);
    let command = |command| crate::direct::command(&host, &root, command);
    let unknown = || Command::Abort(OrderId("o-1".into()));
    let refused = command(unknown());
    assert_eq!(refused.len(), 1);
    assert_eq!(command(unknown()), refused);
    let decided = Command::Decide {
        order: OrderId("o-1".into()),
        request: ide_factory::RequestId("r".into()),
        allow: true,
    };
    assert!(command(decided).is_empty());
}

/// What `call` answers `host` in the end.
fn later(host: &Unbound, call: Call) -> serde_json::Value {
    let (sent, heard) = std::sync::mpsc::channel();
    Served::default().answer_later(host, call, Box::new(move |value| sent.send(value).unwrap()));
    heard.try_recv().unwrap()
}

#[test]
fn a_folder_without_a_factory_makes_and_releases_nothing_and_says_so() {
    let host = Unbound(Leitstand::default());
    let root = PathBuf::from("/no/such/folder");
    let made: Made = serde_json::from_value(later(
        &host,
        Call::AutomationWork {
            root: root.clone(),
            automation: "a-1".into(),
            work: AutomationWork::Issues { most: 3 },
            once: once(),
        },
    ))
    .unwrap();
    assert_eq!(
        made,
        Made::Nothing {
            why: NoOrder::NoFactory
        }
    );
    let waiting: WaitingIssues = serde_json::from_value(later(
        &host,
        Call::WaitingIssues {
            root: root.clone(),
            all: true,
        },
    ))
    .unwrap();
    assert!(waiting.issues.is_empty() && !waiting.failure.is_empty());
    let outcome: ReleaseOutcome = serde_json::from_value(later(
        &host,
        Call::ReleaseIssue {
            root,
            url: "https://github.com/acme/widget/issues/3".into(),
            hash: "h".into(),
            once: once(),
        },
    ))
    .unwrap();
    assert_eq!(
        outcome,
        ReleaseOutcome::Refused {
            why: ReleaseRefusal::NoFactory
        }
    );
    assert_eq!(
        later(&host, Call::Running),
        serde_json::json!([]),
        "others answer at once"
    );
}

#[test]
fn an_order_on_its_way_to_its_factory_counts_as_open_and_working() {
    let leitstand = Leitstand::default();
    let root = PathBuf::from("/arriving");
    let folder = crate::state::Folder::empty(root.join("kept"));
    leitstand.folders.borrow_mut().insert(root.clone(), folder);
    let id = OrderId("o-1".into());
    let order = ide_factory::options::NewOrder {
        title: "Tidy".into(),
        automation: Some("a-1".into()),
        ..Default::default()
    };
    leitstand.note_arriving(&root, &id, &order);
    let host = Unbound(leitstand);
    let states = host
        .0
        .outside_orders()
        .order_states(&root, &[id.clone(), OrderId("o-2".into())])
        .unwrap();
    assert_eq!(states.len(), 1, "one nobody made is left out");
    assert_eq!(
        (states[0].title.as_str(), states[0].standing),
        ("Tidy", OrderStanding::Working)
    );
    let again = Call::AutomationWork {
        root,
        automation: "a-1".into(),
        work: AutomationWork::Issues { most: 1 },
        once: once(),
    };
    let made: Made = serde_json::from_value(later(&host, again)).unwrap();
    assert_eq!(
        made,
        Made::Nothing {
            why: NoOrder::StillOpen {
                order: id,
                title: "Tidy".into()
            }
        }
    );
}
