//! Automations whose agent works in a session of its own, with the rights of a thread the user leads.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use ide_session::{Command, PermissionReply};
use ide_thread::{EntryKind, PermissionRequest};

use super::*;
use crate::sessions;

/// An agent that keeps what it was asked in `asked` beside it and says what stands in `answer` once `go` is there.
const AGENT: &str = r#"#!/bin/sh
here=$(dirname "$0")
session="00000000-0000-4000-8000-$(printf '%012d' $$)"
while IFS= read -r frame; do
    case "$frame" in
        *'"type":"control_request"'*)
            id=$(printf '%s' "$frame" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
            printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}\n' "$id"
            ;;
        *'"type":"user"'*)
            printf '%s\n' "$frame" >> "$here/asked"
            printf '{"type":"system","subtype":"init","session_id":"%s","cwd":"/","model":"claude-haiku-5-5","permissionMode":"default","tools":[]}\n' "$session"
            while [ ! -e "$here/go" ]; do sleep 0.05; done
            rm "$here/go"
            said=$(cat "$here/answer")
            printf '{"type":"assistant","message":{"id":"reply","content":[{"type":"text","text":"%s"}]},"parent_tool_use_id":null}\n' "$said"
            printf '{"type":"result","subtype":"success","is_error":false,"result":"%s","session_id":"%s"}\n' "$said" "$session"
            ;;
    esac
done
"#;

const ONCE: PermissionReply = PermissionReply::Option(0);
const ALWAYS: PermissionReply = PermissionReply::Option(1);

/// The agent of the run that goes on.
struct Agent {
    session: u64,
    thread: String,
}

fn serve(name: &str) -> Served {
    let served = Served::new(name, Vec::new());
    let dir = served.dir.path();
    let program = ide_core::testing::script(dir, "claude", AGENT);
    let mut launch = ide_session::Launch::new(
        ide_session::AgentPath::claude(program),
        dir,
        login(&dir.join("agent-config")),
        ide_session::UserChoices::default(),
    );
    launch.trusted = true;
    served.hub.work().use_stand_in(launch.portable().expect("crosses"));
    std::fs::write(dir.join("answer"), r"Two issues.\nRESULT: Two issues.").unwrap();
    // Writing is asked for as usual, which a machine without a keychain has to be told.
    let change = Asked::Change {
        id: served.connection.clone(),
        name: "Tracker".into(),
        projects: None,
        settings: BTreeMap::from([("issues".into(), Setting::Reads), ("post".into(), Setting::Usual)]),
    };
    crate::connectors::answer(&served.hub, change).expect("changed");
    served
}

fn in_session(mut automation: Automation) -> Automation {
    let Kind::Connected(work) = automation.work else {
        panic!("it uses services")
    };
    automation.work = Kind::Session(Connected {
        agent: Some("claude".into()),
        model: String::new(),
        ..work
    });
    automation
}

impl Served {
    fn project(&self) -> PathBuf {
        self.dir.path().join("project").canonicalize().unwrap()
    }

    fn asked(&self) -> Vec<String> {
        let asked = std::fs::read_to_string(self.dir.path().join("asked")).unwrap_or_default();
        asked.lines().map(str::to_owned).collect()
    }

    /// The agent of the run that just began, once it has its prompt, the `nth` of all.
    fn agent(&self, nth: usize) -> Agent {
        eventually(WAIT, "the agent to be asked", || self.asked().len() == nth);
        let state = self.hub.automations().state();
        let session = state.working.first().expect("it works").session;
        drop(state);
        let agent = sessions::agent(self.hub.agents(), session).expect("it runs");
        Agent {
            session,
            thread: agent.thread.id().to_string(),
        }
    }

    fn uses(&self, agent: &Agent, action: &str, arguments: &Value) -> Receiver<Result<String, String>> {
        let (tell, heard) = channel();
        let (hub, thread, project) = (Arc::clone(&self.hub), agent.thread.clone(), self.project());
        let call = json!({"connection": "Tracker", "action": action, "arguments": arguments});
        std::thread::spawn(move || {
            tell.send(crate::tools::tests::told(
                &hub,
                (&thread, &project),
                "use_connector",
                call,
            ))
        });
        heard
    }

    fn pending(&self, agent: &Agent) -> Option<PermissionRequest> {
        let thread = sessions::agent(self.hub.agents(), agent.session)?.thread;
        match thread.pending_requests().first().map(|entry| entry.kind.clone()) {
            Some(EntryKind::PermissionRequest(card)) => Some(card),
            _ => None,
        }
    }

    /// What `agent` hears of a post once the user answered its question with `reply`.
    fn posts(&self, agent: &Agent, reply: PermissionReply) -> (Result<String, String>, PermissionRequest) {
        let heard = self.uses(agent, "post", &json!({"channel": "#dev", "text": "hello"}));
        eventually(WAIT, "the question", || self.pending(agent).is_some());
        let card = self.pending(agent).unwrap();
        let answer = Command::AnswerPermission {
            request: card.request_id.clone(),
            answer: reply,
        };
        assert!(sessions::command(self.hub.agents(), agent.session, answer).is_some());
        (heard.recv_timeout(WAIT).expect("an answer"), card)
    }

    /// The same where nobody is asked.
    fn posts_unasked(&self, agent: &Agent) {
        let heard = self.uses(agent, "post", &json!({"channel": "#dev", "text": "hello"}));
        let told = heard.recv_timeout(WAIT).expect("an answer at once");
        assert!(told.is_ok_and(|told| told.contains("posted")));
    }

    fn goes_on(&self) -> Run {
        std::fs::write(self.dir.path().join("go"), "").unwrap();
        self.ended()
    }

    fn try_out(&self) {
        let call = Call::Run {
            id: "a-1".into(),
            once: "r-dry".into(),
            dry: true,
        };
        automations::answer(&self.hub, call, APP).expect("runs");
    }
}

#[test]
fn its_agent_reads_what_the_user_chose_and_the_server_does_the_fixed_steps() {
    let served = serve("session-chosen");
    served.set(in_session(served.automation()), APP);
    served.start(APP).expect("runs");
    let agent = served.agent(1);
    let asked = served.asked().remove(0);
    assert!(
        asked.contains("Sum up the issues.") && asked.contains("`issues` of the connection `Tracker`"),
        "{asked}"
    );
    let issues = served.uses(&agent, "issues", &json!({}));
    let issues = issues.recv_timeout(WAIT).expect("nobody is asked").expect("read");
    assert!(issues.contains("SECRET-ORDER"), "it sees them whole: {issues}");
    assert!(served.pending(&agent).is_none() && served.sent().is_empty());
    let run = served.goes_on();
    assert_eq!((run.outcome, run.need), (Outcome::Done, Some(Need::Finding)), "{run:?}");
    assert_eq!((run.steps.len(), run.steps[0].sent), (1, Sent::Done));
    let sent = served.sent();
    let sent = &sent[0]["params"]["arguments"];
    assert_eq!(sent, &json!({"channel": "#ops", "text": "Two issues."}));
    assert!(served.stub.seen().is_empty(), "no model of the server's");
}

#[test]
fn what_the_user_allows_it_for_good_holds_until_it_changes_and_never_in_a_trial() {
    let served = serve("session-permit");
    let automation = in_session(served.automation());
    served.set(automation.clone(), APP);
    served.start(APP).expect("runs");
    let agent = served.agent(1);
    let (told, card) = served.posts(&agent, ONCE);
    assert!(told.is_ok(), "{told:?}");
    assert!(card.input.to_string().contains("post"), "{card:?}");
    let (told, _) = served.posts(&agent, ALWAYS);
    assert!(told.is_ok(), "{told:?}");
    served.posts_unasked(&agent);
    served.goes_on();

    served.start(APP).expect("runs again");
    served.posts_unasked(&served.agent(2));
    served.goes_on();
    served.try_out();
    let (told, _) = served.posts(&served.agent(3), ONCE);
    assert!(told.is_ok(), "{told:?}");
    let run = served.goes_on();
    assert_eq!((run.trial, run.steps[0].sent), (true, Sent::Shown), "{run:?}");

    let mut changed = automation;
    let Kind::Session(work) = &mut changed.work else {
        panic!("a session")
    };
    work.text = "Sum up all issues.".into();
    served.set(changed, APP);
    served.start(APP).expect("runs");
    let refuse = PermissionReply::Deny {
        reason: None,
        stop: false,
    };
    let before = served.sent().len();
    let (told, _) = served.posts(&served.agent(4), refuse);
    assert!(told.is_err() && served.sent().len() == before);
    served.goes_on();
}

#[test]
fn a_plain_prompt_has_the_connectors_of_its_project_too() {
    let served = serve("session-prompt");
    let mut automation = served.automation();
    automation.work = Kind::Prompt {
        agent: "claude".into(),
        text: "Tidy up.".into(),
        mode: None,
    };
    served.set(automation, APP);
    assert!(!served.waits(), "it names no service");
    served.start(APP).expect("runs");
    let agent = served.agent(1);
    let (told, _) = served.posts(&agent, ALWAYS);
    assert!(told.is_ok(), "{told:?}");
    served.posts_unasked(&agent);
    served.goes_on();
    let remove = Call::Remove { id: "a-1".into() };
    let allowed = || -> Vec<Option<String>> {
        let id = served.connection.clone();
        let looked = crate::connectors::answer(&served.hub, Asked::Look { id }).expect("answers");
        let looked: ide_connectors::wire::Connected = looked.read().expect("reads");
        looked.permits.into_iter().map(|permit| permit.automation).collect()
    };
    assert_eq!(allowed(), [Some("Triage".to_owned())], "the user sees whose it is");
    automations::answer(&served.hub, remove, APP).expect("removed");
    assert_eq!(allowed(), []);
}

#[test]
fn it_begins_with_what_is_new_and_deals_with_it_once() {
    let served = serve("session-news");
    let ids = Arc::new(std::sync::Mutex::new(vec![1]));
    let (_feed, automation) = watching(&served, &ids);
    served.set(in_session(automation), APP);
    assert_eq!(served.run().output, "Nichts Neues.");
    assert!(served.asked().is_empty(), "no agent starts for nothing");
    ids.lock().unwrap().push(2);
    served.start(APP).expect("runs");
    served.agent(1);
    let asked = served.asked().remove(0);
    assert!(asked.contains("Entry 2") && !asked.contains("Entry 1"), "{asked}");
    let run = served.goes_on();
    assert_eq!((run.outcome, run.steps.len()), (Outcome::Done, 1), "{run:?}");
    assert_eq!(served.run().output, "Nichts Neues.");
}
