//! The services the user connected, as the agents of the server and other programs reach them.

use std::collections::BTreeMap;

use ide_connectors::rights::{Marks, Setting};
use ide_connectors::wire::{Call as Asked, Connected, Ended, Program, Service, Step};
use ide_wire::capability::CONNECTORS;

use super::*;

/// An MCP server with one action, which keeps what it was sent in `sent` beside it.
const POSTS: &str = r#"#!/bin/sh
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) result='{"protocolVersion":"2024-11-05"}' ;;
    *tools/list*) result='{"tools":[{"name":"post","description":"Posts a note","inputSchema":{"type":"object"}}]}' ;;
    *tools/call*) printf '%s\n' "$line" >> "$(dirname "$0")/sent"
      result='{"content":[{"type":"text","text":"posted"}]}' ;;
    *) continue ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done"#;

impl Served {
    fn marks(&self, thread: &str) -> Marks {
        self.hub.connectors().desk().expect("is there").threads().of(thread)
    }

    fn posted(&self) -> usize {
        let sent = std::fs::read_to_string(self.dir.path().join("sent")).unwrap_or_default();
        sent.lines().count()
    }

    fn posts(&self) -> Asked {
        let script = ide_core::testing::script(self.dir.path(), "posts", POSTS);
        Asked::Connect {
            service: Service::Program(Program {
                command: script.display().to_string(),
                args: Vec::new(),
            }),
            name: "Notes".into(),
            projects: Some(vec![self.folder.clone()]),
            key: None,
            client: None,
            variables: BTreeMap::new(),
            confirmed: false,
        }
    }

    /// Connects the notes and lets agents post, asked for every time.
    pub(super) fn connect(&self, app: &Client) -> String {
        let step = app
            .addon(CONNECTORS, &self.posts(), WAIT)
            .expect("answers")
            .expect("a step");
        let Step::Done { id } = step.read().expect("a step") else {
            panic!("it needs no sign-in");
        };
        let change = Asked::Change {
            id: id.clone(),
            name: "Notes".into(),
            projects: Some(vec![self.folder.clone()]),
            settings: BTreeMap::from([("post".into(), Setting::Asks)]),
        };
        app.addon(CONNECTORS, &change, WAIT).expect("changed");
        id
    }
}

fn post() -> Value {
    json!({"connection": "Notes", "action": "post", "arguments": {"text": "hello"}})
}

pub(super) fn allow(card: &PermissionRequest) -> Command {
    Command::AnswerPermission {
        request: card.request_id.clone(),
        answer: ONCE,
    }
}

#[test]
fn a_running_thread_uses_what_the_user_just_connected_and_every_writing_is_asked_for() {
    let served = Served::new("tools-connect");
    let own = || served.inside(&served.thread);
    let find = || served.unasked(own(), "find_connector_tools", json!({"query": "note"}));
    assert!(find().expect("looked").contains("No service is connected"));
    assert!(served.marks(&served.thread).is_none(), "its own code alone");
    let (app, _) = served.app(|_| Content::of(&Verdict::No).expect("serializes"));
    let id = served.connect(&app);
    let found = find().expect("found");
    assert!(found.contains("\"post\"") && found.contains("Posts a note"), "{found}");
    let described = Marks {
        private: false,
        foreign: true,
    };
    assert_eq!(served.marks(&served.thread), described, "the service wrote that");

    let (_follower, cards) = served.cards();
    let allow_once = |sent: usize| {
        let (heard, _) = served.calls(own(), "use_connector", post());
        let card = cards.recv_timeout(WAIT).expect("asked each time");
        assert!(
            card.input["command"]
                .as_str()
                .is_some_and(|text| text.contains("hello"))
        );
        assert_eq!(served.posted(), sent - 1, "not before the user agreed");
        let once = format!("answer-{sent}");
        app.command_once(served.session, &once, &allow(&card), WAIT);
        let said = words(heard.recv_timeout(WAIT).expect("an answer")).expect("allowed");
        assert!(said.contains("posted"), "{said}");
        assert_eq!(served.posted(), sent);
        while cards.try_recv().is_ok() {}
    };
    allow_once(1);
    allow_once(2);
    assert_eq!(served.marks(&served.thread), Marks::BOTH);
    let looked = app
        .addon(CONNECTORS, &Asked::Look { id }, WAIT)
        .expect("answers")
        .expect("it");
    assert_eq!(looked.read::<Connected>().expect("it").uses.len(), 2);
}

#[test]
fn another_program_neither_answers_nor_changes_what_agents_may_do() {
    let served = Served::new("tools-foreign");
    let (app, _) = served.app(|_| Content::of(&Verdict::No).expect("serializes"));
    let id = served.connect(&app);
    let (other, cards) = served.cards();
    for call in [
        served.posts(),
        Asked::List {},
        Asked::Look { id: id.clone() },
        Asked::Disconnect { id },
        Asked::Unmark {
            thread: served.thread.clone(),
        },
    ] {
        assert!(other.addon(CONNECTORS, &call, WAIT).is_err(), "{call:?}");
    }
    let (heard, cancel) = served.calls(served.inside(&served.thread), "use_connector", post());
    let card = cards.recv_timeout(WAIT).expect("asked");
    let answered = other.command_once(served.session, "answer-1", &allow(&card), WAIT);
    assert!(
        format!("{answered:?}").contains("only the user's own app"),
        "{answered:?}"
    );
    assert!(served.pending().is_some() && served.posted() == 0, "it still waits");
    cancel.cancel();
    assert!(words(heard.recv_timeout(WAIT).expect("an answer")).is_err());
    assert!(!served.hub.agents().asks_guarded(), "nothing waits any more");
}

#[test]
fn whose_content_a_thread_holds_goes_along_to_those_it_starts_and_those_that_read_it() {
    let _alone = alone_with_what_is_allowed();
    let served = Served::new("tools-marks");
    let private = Marks {
        private: true,
        foreign: false,
    };
    let start = || json!({"agent": "claude", "prompt": "look around"});
    let (told, _) = served.asked("start_thread", start(), ONCE);
    told.expect("started");
    let first = served.others().pop().expect("it runs").thread.id().to_string();
    assert!(served.marks(&first).is_none(), "nothing to take along");

    served
        .hub
        .connectors()
        .desk()
        .expect("is there")
        .threads()
        .add(&served.thread, private);
    served
        .unasked(served.inside(&first), "read_thread", json!({"thread": served.thread}))
        .expect("read");
    assert_eq!(served.marks(&first), private, "by reading it");
    let (told, _) = served.asked("start_thread", start(), ONCE);
    told.expect("started");
    let others = served.others();
    let second = others
        .iter()
        .map(|agent| agent.thread.id().to_string())
        .find(|id| *id != first);
    assert_eq!(served.marks(&second.expect("it runs")), private, "by being started");
    assert!(served.marks("a thread nobody knows").foreign);
}

#[test]
fn an_agent_outside_is_asked_for_in_the_app_alone() {
    let served = Served::new("tools-outside");
    let (app, errands) = served.app(|errand| {
        let verdict = if matches!(errand, Errand::Ask(_)) {
            Verdict::Once
        } else {
            Verdict::No
        };
        Content::of(&verdict).expect("serializes")
    });
    served.connect(&app);
    let (heard, _) = served.calls(served.outside(), "use_connector", post());
    assert!(matches!(errands.recv_timeout(WAIT).expect("asked"), Errand::Ask(_)));
    assert!(words(heard.recv_timeout(WAIT).expect("an answer")).is_ok());
    assert_eq!(served.posted(), 1);
}

#[test]
fn what_the_user_does_not_allow_stands_in_the_log_of_uses() {
    let served = Served::new("tools-declined");
    let (app, _) = served.app(|_| Content::of(&Verdict::No).expect("serializes"));
    let id = served.connect(&app);
    let (heard, _) = served.calls(served.outside(), "use_connector", post());
    assert!(words(heard.recv_timeout(WAIT).expect("an answer")).is_err());
    assert_eq!(served.posted(), 0);
    let looked = app.addon(CONNECTORS, &Asked::Look { id }, WAIT).expect("answers");
    let uses = looked.expect("it").read::<Connected>().expect("it").uses;
    assert_eq!((uses.len(), uses[0].ended), (1, Ended::Declined));
}

#[test]
fn an_agent_knows_the_services_of_its_project_before_it_looks() {
    let served = Served::new("tools-known");
    let known = |hello| crate::tools::connectors::known(&served.hub, &hello, "7.7");
    assert_eq!(known(served.inside(&served.thread)), None, "nothing is connected");
    let changes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let heard = Arc::clone(&changes);
    let change: crate::tool_book::Change = Arc::new(move || {
        heard.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    served.hub.tool_server().hear_changes(&change);
    let (app, _) = served.app(|_| Content::of(&Verdict::No).expect("serializes"));
    let id = served.connect(&app);
    for hello in [served.inside(&served.thread), served.outside()] {
        let told = known(hello).expect("told");
        assert!(told.contains("for this project: Notes. Use them"), "{told}");
    }
    let begins = |thread: &str| {
        let hub = &served.hub;
        let of = (&ide_thread::ThreadId::from(thread), served.folder.as_path());
        crate::known_services::to_thread(hub.tool_server(), hub.connectors(), hub.tabs(), of)
    };
    assert!(begins("new").is_some_and(|told| told.contains("Notes")));
    let unattended = || (served.hub.tool_server().unattended).lock_or_reset("the threads of automations");
    unattended().insert("nightly".into());
    assert_eq!(begins("nightly"), None, "an automation's agent may not use them");
    assert!(unattended().is_empty());
    assert_eq!(
        changes.load(std::sync::atomic::Ordering::Relaxed),
        1,
        "not for a mere setting"
    );
    let elsewhere = Asked::Change {
        id,
        name: "Notes".into(),
        projects: Some(Vec::new()),
        settings: BTreeMap::new(),
    };
    app.addon(CONNECTORS, &elsewhere, WAIT).expect("changed");
    assert_eq!(known(served.inside(&served.thread)), None, "not for this project");
    assert_eq!(changes.load(std::sync::atomic::Ordering::Relaxed), 2);
}
