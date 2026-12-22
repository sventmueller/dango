use std::path::Path;
use std::rc::Rc;

use ide_factory::{HunkId, Refused};

use super::*;
use crate::Leitstand;

fn once() -> String {
    "c".into()
}

fn across<T: Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
    serde_json::from_str(&serde_json::to_string(value).unwrap()).unwrap()
}

#[test]
fn the_calls_cross_as_json_with_what_they_carry() {
    let order = OrderId("o-7".into());
    let accept = Call::Command {
        root: "/w".into(),
        command: Command::Accept {
            order: order.clone(),
            fingerprint: "f".into(),
            rejected: vec![HunkId("h".into())],
        },
        once: once(),
    };
    assert_eq!(accept.once(), Some("c"));
    let Call::Command {
        root,
        command: Command::Accept { rejected, .. },
        ..
    } = across(&accept)
    else {
        panic!("the command crosses as itself");
    };
    assert_eq!((root, rejected), (PathBuf::from("/w"), vec![HunkId("h".into())]));
    let settings = Call::Settings {
        revision: 3,
        defaults: UserDefaults::default(),
    };
    assert!(matches!(across(&settings), Call::Settings { revision: 3, .. }));
    let picture = Call::KeepFile {
        root: "/w".into(),
        draft: "d-1".into(),
        file: KeptFile::Picture {
            name: "a.png".into(),
            data: vec![1, 2],
        },
    };
    assert!(matches!(across(&picture), Call::KeepFile { file: KeptFile::Picture { data, .. }, .. } if data == [1, 2]));
}

#[test]
fn what_the_views_read_crosses_back_as_it_left() {
    let notices = Notices {
        problems: vec![ide_factory::RestoreProblem {
            log: 0,
            order: Some(OrderId("o-1".into())),
            cut: true,
            stopped_at: Some(4),
            unreadable: false,
        }],
        ..Notices::default()
    };
    assert_eq!(across(&notices), notices);
    let panel = ide_factory::panel::Panel::default();
    assert_eq!(across(&panel), panel);
    let refusals = not_now();
    assert_eq!(across(&refusals)[0].why, Refused::NotNow);
    let event = Event::DraftStarted {
        root: "/w".into(),
        draft: "d-1".into(),
        outcome: Err(vec!["no".into()]),
    };
    assert_eq!(across(&event), event);
}

#[test]
fn a_forge_and_an_account_cross_without_the_keychain() {
    let forge = ide_ci::candidates("git@github.com:acme/widget.git", &[]).remove(0);
    let crossed = across(&Forge::of("origin".into(), &forge, Some("t".into())));
    assert_eq!(crossed.forge(), forge);
    assert_eq!(
        (crossed.remote.as_str(), crossed.token.as_deref()),
        ("origin", Some("t"))
    );
    let own_server = ide_ci::candidates("git@codeberg.org:acme/widget.git", &[]).remove(0);
    let mut crossed = across(&Forge::of("origin".into(), &own_server, None));
    assert_eq!(crossed.forge(), own_server);
    crossed.kind = None;
    crossed.gitlab = true;
    assert_eq!(crossed.forge().kind, ide_ci::Kind::GitLab, "as an older peer says it");
    let harness = ide_session::accounts::Harness::Claude;
    let own = ide_session::accounts::Account::own("Eigenes", harness);
    let chosen = ide_session::accounts::Chosen {
        account: own.clone(),
        accounts: "/accounts".into(),
        key: Some("sk".into()),
    };
    let back = across(&Account::of(&chosen)).chosen(harness).unwrap();
    assert_eq!((&back.account, back.key.as_deref()), (&own, Some("sk")));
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
        Call::StartDraft {
            root: root.clone(),
            draft: Draft::new("d-1", 1),
            once: once(),
        },
        Call::ChooseSetup {
            root: root.clone(),
            runs: vec!["make".into()],
            copied: vec![true],
            sandbox: GateSandbox::Relaxed,
        },
        Call::ConfirmSetup(root.clone()),
        Call::ReloadRules(root.clone()),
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
        Call::Drafts(root.clone()),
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
