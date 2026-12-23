use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::explain::Explained;
use serde_json::json;
use splat_i18n::t;

use super::super::model::{
    Blocked, Goal, GoalStatus, Hook, PluginCaps, PluginStep, ReviewTarget, Scope, StatusSection, Transport,
};
use super::super::{Done, Manage, cannot};
use super::*;
use crate::handle::{HandleCall, HandleLink, HandleReply};
use crate::path::PathKind;

/// A management with a few answers of its own, which records the calls it gets.
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
}

impl Manage for Fake {
    fn live(&self) -> bool {
        true
    }

    fn status(&self, done: Done<Vec<StatusSection>>) {
        done(Ok(vec![StatusSection {
            title: "Konto".into(),
            rows: vec![(Some("Modell".into()), "gpt".into())],
        }]));
    }

    fn plugin_install(&self, id: &str, scope: Scope, update: bool, accept: Option<String>, done: Done<PluginStep>) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{id} {scope:?} {update} {accept:?}"));
        done(Ok(PluginStep::Note(id.to_string())));
    }

    fn mcp_sign_in(&self, _name: &str, done: Done<Option<String>>) {
        done(Err(Explained("nope".into())));
    }

    fn feedback_sends(&self) -> Option<&'static str> {
        Some(t(
            "Codex sendet an OpenAI: deine Beschreibung und die Protokolle dieser Sitzung, mit den Befehlen und Pfaden darin.",
        ))
    }

    fn hooks_blocked(&self) -> Blocked {
        Some(t("Codex ändert Hooks nur in seinen Dateien."))
    }

    fn hook_remove(&self, hook: &Hook, done: Done<()>) {
        self.calls.lock().unwrap().push(format!("remove {}", hook.event));
        done(Ok(()));
    }
}

/// A link that carries each call as JSON text to `manage` in this process, as the server does.
struct Loop {
    manage: Arc<Fake>,
    places: Mutex<Vec<PlaceSpec>>,
}

impl Loop {
    fn answer(&self, call: HandleCall) -> Option<HandleReply> {
        let call: HandleCall = serde_json::from_str(&serde_json::to_string(&call).ok()?).ok()?;
        let (place, call) = match call {
            HandleCall::Manage { place, call } => (place, call),
            HandleCall::IsReady => return Some(HandleReply::Flag(true)),
            HandleCall::IsEnded => return Some(HandleReply::Flag(false)),
            _ => return None,
        };
        self.places.lock().unwrap().push(place);
        let (tx, rx) = channel();
        call.run(&*self.manage, Box::new(move |reply| tx.send(reply).unwrap()));
        let reply = HandleReply::Manage(rx.recv_timeout(Duration::from_secs(10)).ok()?);
        serde_json::from_str(&serde_json::to_string(&reply).ok()?).ok()
    }
}

impl HandleLink for Loop {
    fn call(&self, call: HandleCall) -> Option<HandleReply> {
        self.answer(call)
    }

    fn call_then(&self, call: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
        done(self.answer(call));
    }
}

/// A link to a process that does not answer.
struct Silent;

impl HandleLink for Silent {
    fn call(&self, _call: HandleCall) -> Option<HandleReply> {
        None
    }

    fn call_then(&self, _call: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
        done(None);
    }
}

fn forward(link: Arc<dyn HandleLink>) -> forward::Forward {
    let handle = Handle::remote(PathKind::Codex, link);
    let remote = match handle.inner() {
        Inner::Remote(remote) => Some(remote.clone()),
        _ => None,
    };
    forward::Forward::new(
        remote.expect("a remote handle"),
        PlaceSpec {
            cwd: "/p".into(),
            styles: Some(("default".into(), vec!["default".into(), "explain".into()])),
        },
    )
}

fn answered<T: Send + 'static>() -> (Done<T>, Receiver<Result<T, Explained>>) {
    let (tx, rx) = channel();
    (Box::new(move |answer| tx.send(answer).unwrap()), rx)
}

fn hook() -> Hook {
    Hook {
        event: "PreToolUse".into(),
        matcher: "Bash".into(),
        kind: "command".into(),
        text: "true".into(),
        place: "settings.json".into(),
        source: "user".into(),
        definition: Some(json!({"type": "command", "command": "true"})),
    }
}

#[test]
fn calls_and_replies_cross_as_json_text_unchanged() {
    let calls = [
        ManageCall::Status,
        ManageCall::PluginInstall {
            id: "p@m".into(),
            scope: Scope::Project,
            update: true,
            accept: Some("abc".into()),
        },
        ManageCall::HookReplace {
            old: hook(),
            draft: crate::manage::model::HookDraft {
                event: "Stop".into(),
                matcher: String::new(),
                command: "true".into(),
                timeout: Some(5),
                scope: Scope::User,
            },
        },
        ManageCall::McpAdd(crate::manage::model::McpDraft {
            name: "docs".into(),
            transport: Transport::Http,
            command: Vec::new(),
            url: "https://x.example/mcp".into(),
            env: vec![("A".into(), "1".into())],
            headers: Vec::new(),
            scope: Scope::User,
        }),
        ManageCall::SetGoal {
            objective: None,
            status: Some(GoalStatus::Paused),
        },
        ManageCall::Review(ReviewTarget::Commit {
            sha: "abc".into(),
            title: None,
        }),
    ];
    for call in calls {
        let text = serde_json::to_string(&call).unwrap();
        assert_eq!(serde_json::from_str::<ManageCall>(&text).unwrap(), call, "{text}");
    }
    let replies = [
        ManageReply::Done(Ok(())),
        ManageReply::Address(Ok(None)),
        ManageReply::Text(Err(Explained("nope".into()))),
        ManageReply::Goal(Ok(Some(Goal {
            objective: "ship".into(),
            status: GoalStatus::Active,
            token_budget: None,
            tokens_used: 3,
            seconds_used: 4,
        }))),
        ManageReply::Abilities(Ok(Box::new(facts_of(&Fake::default())))),
    ];
    for reply in replies {
        let text = serde_json::to_string(&reply).unwrap();
        assert_eq!(serde_json::from_str::<ManageReply>(&text).unwrap(), reply, "{text}");
    }
}

#[test]
fn a_reason_comes_back_as_the_same_text_and_an_unknown_one_still_greys() {
    let caps = PluginCaps {
        scopes: vec![
            (Scope::User, None),
            (
                Scope::Local,
                Some(t("Codex installiert Plugins nur für alle deine Projekte.")),
            ),
        ],
        ..PluginCaps::all()
    };
    let text = serde_json::to_string(&caps).unwrap();
    assert_eq!(serde_json::from_str::<PluginCaps>(&text).unwrap(), caps);
    let foreign = text.replace("Codex installiert Plugins nur für alle deine Projekte.", "unheard of");
    let read: PluginCaps = serde_json::from_str(&foreign).unwrap();
    assert_eq!(read.scopes[1].1, cannot());
}

#[test]
fn a_remote_management_forwards_every_call_with_the_tabs_place() {
    let manage = Arc::new(Fake::default());
    let link = Arc::new(Loop {
        manage: Arc::clone(&manage),
        places: Mutex::default(),
    });
    let remote = forward(link.clone());
    assert!(remote.live());

    let (done, rx) = answered();
    remote.status(done);
    assert_eq!(rx.recv().unwrap().unwrap()[0].rows[0].1, "gpt");

    let (done, rx) = answered();
    remote.plugin_install("p@m", Scope::Local, false, Some("h".into()), done);
    assert_eq!(rx.recv().unwrap().unwrap(), PluginStep::Note("p@m".into()));

    let (done, rx) = answered();
    remote.hook_remove(&hook(), done);
    assert!(rx.recv().unwrap().is_ok());
    assert_eq!(
        *manage.calls.lock().unwrap(),
        ["p@m Local false Some(\"h\")", "remove PreToolUse"]
    );

    let (done, rx) = answered();
    remote.mcp_sign_in("docs", done);
    assert_eq!(rx.recv().unwrap().unwrap_err().0, "nope");

    let (done, rx) = answered::<()>();
    remote.sign_out(done);
    assert_eq!(rx.recv().unwrap().unwrap_err().0, crate::manage::unavailable().0);

    assert!(
        link.places
            .lock()
            .unwrap()
            .iter()
            .all(|place| place.cwd.as_os_str() == "/p")
    );
}

#[test]
fn what_a_remote_management_answers_at_once_is_asked_once() {
    let manage = Arc::new(Fake::default());
    let link = Arc::new(Loop {
        manage,
        places: Mutex::default(),
    });
    let remote = forward(link.clone());
    assert_eq!(
        remote.hooks_blocked(),
        Some(t("Codex ändert Hooks nur in seinen Dateien."))
    );
    assert_eq!(remote.feedback_sends(), Fake::default().feedback_sends());
    assert_eq!(remote.mcp_caps(), Fake::default().mcp_caps());
    assert_eq!(remote.plugin_caps(), Fake::default().plugin_caps());
    assert_eq!(remote.skills_blocked(), None);
    assert_eq!(link.places.lock().unwrap().len(), 1);
}

#[test]
fn a_remote_management_whose_process_is_gone_says_so() {
    let remote = forward(Arc::new(Silent));
    assert!(!remote.live());
    assert_eq!(remote.hooks_blocked(), cannot());
    let (done, rx) = answered();
    remote.status(done);
    assert_eq!(rx.recv().unwrap().unwrap_err().0, crate::words::gone().0);
}

/// A link whose process answers only once `answers` is set, as one that reads its answers later does.
struct Later {
    answers: std::sync::atomic::AtomicBool,
    inner: Loop,
}

impl HandleLink for Later {
    fn call(&self, call: HandleCall) -> Option<HandleReply> {
        self.answers
            .load(std::sync::atomic::Ordering::SeqCst)
            .then(|| self.inner.answer(call))
            .flatten()
    }

    fn call_then(&self, call: HandleCall, done: Box<dyn FnOnce(Option<HandleReply>) + Send>) {
        done(self.call(call));
    }
}

#[test]
fn facts_that_did_not_come_yet_are_asked_again_and_kept_once_they_did() {
    let link = Arc::new(Later {
        answers: std::sync::atomic::AtomicBool::new(false),
        inner: Loop {
            manage: Arc::new(Fake::default()),
            places: Mutex::default(),
        },
    });
    let remote = forward(link.clone());
    assert_eq!(remote.hooks_blocked(), cannot(), "nothing known yet");
    link.answers.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        remote.hooks_blocked(),
        Some(t("Codex ändert Hooks nur in seinen Dateien."))
    );
    link.answers.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(remote.feedback_sends(), Fake::default().feedback_sends(), "kept");
}
