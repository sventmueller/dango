mod alone;
mod code;
mod connectors;
mod freer;
mod mac;
mod order_services;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ide_agent_core::language::Cancellation;
use ide_agent_host::notify::{Notice, Notifier};
use ide_core::testing::{Scratch, scratch};
use ide_core::{LockIgnoringPoison, LockRepairing};
use ide_mcp::catalog;
use ide_mcp::link::{Hello, Outcome, Part};
use ide_mcp::policy::Permit;
use ide_mcp::wire::{Errand, Verdict};
use ide_server_agents::testing::{WAIT, local, login, thread};
use ide_session::{Command, PermissionReply, PortableLaunch, handover};
use ide_thread::{EntryKind, PermissionRequest};
use ide_wire::{ClientKind, Content, Endpoint, Event, NewTab, Opening};
use serde_json::{Value, json};
use splat_i18n::tf;

use super::calls::{Call, carry_out};
use crate::calls::TabCall;
use crate::tab_calls;
use crate::{Client, Hub, sessions};

const ONCE: PermissionReply = PermissionReply::Option(0);
const ALWAYS: PermissionReply = PermissionReply::Option(1);

fn refuse() -> PermissionReply {
    PermissionReply::Deny {
        reason: Some("not today".into()),
        stop: false,
    }
}

/// A `claude` whose turn ends at once, or with `work` in the prompt when it is interrupted.
pub(crate) fn claude(dir: &std::path::Path) -> PortableLaunch {
    let body = r#"#!/bin/sh
session="00000000-0000-4000-8000-$(printf '%012d' $$)"
done="{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"done\",\"session_id\":\"$session\"}"
while IFS= read -r frame; do
    case "$frame" in
        *'"type":"control_request"'*)
            id=$(printf '%s' "$frame" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
            printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}\n' "$id"
            case "$frame" in *interrupt*) printf '%s\n' "$done" ;; esac
            ;;
        *'"type":"user"'*)
            case "$frame" in *"tests are missing"*) echo handed > "$(dirname "$0")/handed" ;; esac
            printf '{"type":"system","subtype":"init","session_id":"%s","cwd":"/","model":"claude-haiku-5-5","permissionMode":"default","tools":[]}\n' "$session"
            case "$frame" in *work*) ;; *) printf '%s\n' "$done" ;; esac
            ;;
    esac
done
"#;
    let program = ide_core::testing::script(dir, "claude", body);
    let mut launch = ide_session::Launch::new(
        ide_session::AgentPath::claude(program),
        dir,
        login(&dir.join("config")),
        ide_session::UserChoices::default(),
    );
    launch.trusted = true;
    launch.portable().expect("crosses")
}

/// A server with one trusted project and an agent in a tab of it.
struct Served {
    hub: Arc<Hub>,
    endpoint: Endpoint,
    session: u64,
    thread: String,
    folder: PathBuf,
    /// Hears each time the thread begins to wait for the user.
    waits: Receiver<()>,
    /// Hears each time a client came or went.
    clients: Receiver<()>,
    dir: Scratch,
}

/// Tells when a thread waits for the user, which the server says nothing of while an app is there.
struct Told(Sender<()>);

impl Notifier for Told {
    fn post(&self, notice: &Notice) {
        if notice.body == tf("{} wartet auf deine Antwort.", &["Claude"]) {
            self.0.send(()).expect("the test listens");
        }
    }
}

/// Held by the tests that rely on what the user allowed for good, as the servers of all tests keep it in one file.
static ALLOWED: Mutex<()> = Mutex::new(());

fn alone_with_what_is_allowed() -> MutexGuard<'static, ()> {
    ALLOWED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The question the thread of `session` waits with.
fn waiting(hub: &Hub, session: u64) -> Option<PermissionRequest> {
    let thread = thread(hub.agents(), session);
    match thread.pending_requests().first().map(|entry| entry.kind.clone()) {
        Some(EntryKind::PermissionRequest(card)) => Some(card),
        _ => None,
    }
}

impl Served {
    fn new(name: &str) -> Served {
        // What the user allowed for good lies in the data folder, which must not be the one of this machine's user.
        ide_core::paths::set_home(scratch("server-tools-home").keep());
        let dir = Scratch::new(name);
        let folder = dir.path().join("shop");
        std::fs::create_dir_all(&folder).expect("a folder");
        let folder = folder.canonicalize().expect("a folder");
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = Hub::new("9.9.9", |_| {});
        crate::connectors::stand_in(&hub, &dir.path().join("connectors"));
        crate::serve(endpoint.listen().expect("listens"), Arc::clone(&hub)).expect("serves");
        let (tell, waits) = channel();
        hub.set_notifier(Arc::new(Told(tell)));
        let (tell, clients) = channel();
        hub.on_clients(move || tell.send(()).unwrap_or_default());
        let workspace = hub.tabs().list_for_test(&folder, true);
        let mut environment = login(&dir.path().join("config"));
        environment.retain(|(name, _)| name != "PATH");
        environment.push(("PATH".into(), format!("{}:/usr/bin:/bin", dir.path().display())));
        hub.agents().assume_login_environment(environment);
        let launch = claude(dir.path());
        hub.work().use_stand_in(launch.clone());
        let mut launch = launch;
        launch.folder.clone_from(&folder);
        let open = TabCall::Open(NewTab {
            once: "k-1".into(),
            workspace,
            title: Some("Checkout".into()),
            opening: Opening::Agent {
                agent: "claude".into(),
                launch: Some(Content::of(&launch).expect("serializes")),
            },
            at: None,
        });
        let opened = tab_calls::answer(hub.work(), open, &crate::origin::local());
        assert!(matches!(opened, ide_wire::Reply::Tab(_)), "{opened:?}");
        let agent = sessions::agents(hub.agents()).pop().expect("its session runs");
        Served {
            endpoint,
            session: agent.id,
            thread: agent.thread.id().to_string(),
            folder,
            hub,
            waits,
            clients,
            dir,
        }
    }

    fn inside(&self, thread: &str) -> Hello {
        Hello {
            thread: Some(thread.to_owned()),
            client: None,
            folder: self.folder.clone(),
            proof: None,
        }
    }

    fn outside(&self) -> Hello {
        Hello {
            thread: None,
            client: Some("codex".into()),
            folder: self.folder.clone(),
            proof: None,
        }
    }

    /// Has the agent of `hello` call `tool`, from a thread of its own.
    fn calls(&self, hello: Hello, tool: &str, arguments: Value) -> (Receiver<Outcome>, Cancellation) {
        let cancel = Cancellation::new();
        let call = Call {
            hello: Arc::new(hello),
            starter: "7.7".into(),
            tool: catalog::find(tool).expect("a tool"),
            arguments,
            cancel: cancel.clone(),
        };
        assert_eq!(call.tool.misfit(&call.arguments), None);
        let (tell, heard) = channel();
        let hub = Arc::clone(&self.hub);
        std::thread::spawn(move || tell.send(carry_out(&hub, &call)));
        (heard, cancel)
    }

    /// What `tool` tells the agent of `hello`, without a question to the user.
    fn unasked(&self, hello: Hello, tool: &str, arguments: Value) -> Result<String, String> {
        let told = words(
            self.calls(hello, tool, arguments)
                .0
                .recv_timeout(WAIT)
                .expect("an answer"),
        );
        assert_eq!(self.pending().map(|card| card.title), None, "{tool} asks nothing");
        told
    }

    /// What `tool` tells the agent of the tab once the user answered the question with `reply`; also the question.
    fn asked(
        &self,
        tool: &str,
        arguments: Value,
        reply: PermissionReply,
    ) -> (Result<String, String>, PermissionRequest) {
        let (heard, _) = self.calls(self.inside(&self.thread), tool, arguments);
        let card = self.card();
        let answer = Command::AnswerPermission {
            request: card.request_id.clone(),
            answer: reply,
        };
        assert!(sessions::command(self.hub.agents(), self.session, answer).is_some());
        (words(heard.recv_timeout(WAIT).expect("an answer")), card)
    }

    fn pending(&self) -> Option<PermissionRequest> {
        waiting(&self.hub, self.session)
    }

    fn card(&self) -> PermissionRequest {
        self.waits.recv_timeout(WAIT).expect("the thread waits");
        self.pending().expect("it waits")
    }

    /// Hears the cards the thread shows from now on; [`Self::card`] hears none while an app is there, as the server then
    /// posts no notice.
    fn cards(&self) -> (Client, Receiver<PermissionRequest>) {
        let client = Client::connect(&self.endpoint, ClientKind::Cli, "1").expect("connects");
        let (hub, session) = (Arc::clone(&self.hub), self.session);
        let (tell, heard) = channel();
        client.on_event(move |event| {
            if matches!(event, Some(Event::SessionFed { .. }))
                && let Some(card) = waiting(&hub, session)
            {
                tell.send(card).unwrap_or_default();
            }
        });
        (client, heard)
    }

    /// A Mac client that hands every errand on and answers it with what `answer` gives.
    fn app(&self, answer: impl Fn(&Errand) -> Content + Send + Sync + 'static) -> (Arc<Client>, Receiver<Errand>) {
        let client = Arc::new(Client::connect(&self.endpoint, ClientKind::Mac, "1").expect("connects"));
        let replier = Arc::downgrade(&client);
        let (tell, heard) = channel();
        client.on_question(move |question| {
            let Some(client) = replier.upgrade() else { return };
            let errand: Errand = question.call.read().expect("an errand");
            client.answer(&question, Some(answer(&errand)));
            tell.send(errand).expect("the test listens");
        });
        self.clients.recv_timeout(WAIT).expect("the app greeted");
        (client, heard)
    }

    /// The threads of the project beside that of the tab the test began with.
    fn others(&self) -> Vec<sessions::Agent> {
        let mut agents = sessions::agents(self.hub.agents());
        agents.retain(|agent| agent.id != self.session);
        agents
    }
}

fn words(outcome: Outcome) -> Result<String, String> {
    let text = outcome.parts.into_iter().map(|part| match part {
        Part::Text(text) => text,
        Part::Picture { media_type, .. } => media_type,
    });
    let text = text.collect::<Vec<_>>().join("\n");
    if outcome.failed { Err(text) } else { Ok(text) }
}

/// What `tool` tells the agent of `thread`, which works in `folder` of `hub`, where nobody needs to be asked.
pub(crate) fn told(
    hub: &Arc<Hub>,
    (thread, folder): (&str, &std::path::Path),
    tool: &str,
    arguments: Value,
) -> Result<String, String> {
    let hello = Hello {
        thread: Some(thread.to_owned()),
        client: None,
        folder: folder.to_owned(),
        proof: None,
    };
    let call = Call {
        hello: Arc::new(hello),
        starter: "7.7".into(),
        tool: catalog::find(tool).expect("a tool"),
        arguments,
        cancel: Cancellation::new(),
    };
    words(carry_out(hub, &call))
}

/// An agent outside of the app that works in `folder` and was started for `tool` alone.
fn outsider(hub: &Hub, folder: &std::path::Path, tool: &str) -> (Hello, super::calls::Who) {
    let hello = Hello {
        thread: None,
        client: Some("codex".into()),
        folder: folder.to_owned(),
        proof: None,
    };
    let who = super::calls::who(hub, &hello, tool, &[]).unwrap_or_else(|why| panic!("{why}"));
    (hello, who)
}

/// What the marks of the agent that [`of_servers`] has call `tool` go by.
pub(crate) fn key_of(hub: &Hub, folder: &std::path::Path, tool: &str) -> String {
    outsider(hub, folder, tool).1.key
}

/// What `tool`, one about other servers, tells an agent in `folder` that the user let use it.
pub(crate) fn of_servers(
    hub: &Arc<Hub>,
    folder: &std::path::Path,
    tool: &str,
    arguments: Value,
) -> Result<String, String> {
    let (hello, who) = outsider(hub, folder, tool);
    let call = Call {
        hello: Arc::new(hello),
        starter: tool.to_owned(),
        tool: catalog::find(tool).expect("a tool"),
        arguments,
        cancel: Cancellation::new(),
    };
    match tool {
        "work_on_server" => super::servers::work(hub, &call, &who).map_err(String::from),
        _ => words(super::servers::connector(hub, &call, &who).map_err(String::from)?),
    }
}

#[test]
fn without_an_app_an_agent_reads_and_hears_at_once_what_needs_the_window() {
    let served = Served::new("tools-alone");
    let own = || served.inside(&served.thread);
    let listed = served.unasked(own(), "workspaces", json!({})).expect("listed");
    assert!(listed.contains(&served.folder.display().to_string()) && listed.contains(&served.thread));
    assert!(listed.contains("closed: the browser_*"), "{listed}");
    let read = served.unasked(own(), "read_thread", json!({"thread": served.thread}));
    assert!(read.is_ok(), "{read:?}");
    for (tool, arguments) in [
        ("browser_open", json!({"url": "http://localhost:5173"})),
        ("show_file", json!({"path": "a.rs"})),
        (
            "rename_symbol",
            json!({"path": "a.rs", "line": 1, "symbol": "sum", "new_name": "total"}),
        ),
    ] {
        let why = served.unasked(own(), tool, arguments).expect_err(tool);
        assert!(why.contains("not open now") && why.contains("works again"), "{why}");
    }
}

#[test]
fn an_effect_waits_for_the_user_every_time_and_happens_only_once_allowed() {
    let served = Served::new("tools-effects");
    let command = || json!({"command": "touch ran.txt"});
    let ran = || served.folder.join("ran.txt").exists();
    let (told, card) = served.asked("run_in_terminal", command(), refuse());
    let why = told.expect_err("refused");
    assert!(why.contains("did not allow") && why.contains("not today"), "{why}");
    assert_eq!(card.input["command"], "touch ran.txt", "the user reads the command");
    assert!(!ran() && served.hub.terminals().list().is_empty());

    let (told, _) = served.asked("run_in_terminal", command(), ONCE);
    assert!(told.is_ok(), "{told:?}");
    assert_eq!(served.hub.terminals().list().len(), 1);

    let (heard, cancel) = served.calls(served.inside(&served.thread), "run_in_terminal", command());
    served.card();
    cancel.cancel();
    assert!(words(heard.recv_timeout(WAIT).expect("an answer")).is_err());
    assert_eq!(
        served.pending().map(|card| card.title),
        None,
        "the question is taken back"
    );
}

/// One test, as all of it keeps something in the user's one state file.
#[test]
fn an_agent_leads_those_it_started_and_hands_its_task_over() {
    let _alone = alone_with_what_is_allowed();
    let served = Served::new("tools-leads");
    let own = || served.inside(&served.thread);
    let start = |prompt: &str| json!({"agent": "claude", "prompt": prompt});
    let (told, card) = served.asked("start_thread", start("work on tests"), ALWAYS);
    assert!(
        card.title.is_some_and(|title| title.contains("Checkout")),
        "it names the agent"
    );
    let told = told.expect("started");
    let led = served
        .others()
        .pop()
        .expect("a session of its own")
        .thread
        .id()
        .to_string();
    assert!(told.contains(&led), "{told}");
    let tab = served
        .hub
        .tabs()
        .kept()
        .workspaces
        .into_iter()
        .flat_map(|w| w.tabs)
        .next_back();
    let by = tab.and_then(|tab| tab.opened_by).expect("the tab says who opened it");
    assert!(by.leader().is_some());

    let why = served
        .unasked(served.inside(&led), "start_thread", start("work"))
        .expect_err("one deep");
    assert!(why.contains("Another agent started you"), "{why}");
    let why = served.unasked(own(), "send_prompt", json!({"thread": served.thread, "text": "x"}));
    assert!(why.expect_err("not its own").contains("only lead threads you started"));

    for _ in 0..2 {
        served
            .unasked(own(), "start_thread", start("work"))
            .expect("allowed for good");
    }
    let why = served
        .unasked(own(), "start_thread", start("work"))
        .expect_err("one too many");
    assert!(why.contains("wait_for_threads"), "{why}");

    let waits = json!({"threads": [led], "seconds": 0});
    let state = served.unasked(own(), "wait_for_threads", waits).expect("looked");
    assert!(state.contains(&format!("{led}: running")), "{state}");
    served
        .unasked(own(), "stop_thread", json!({"thread": led}))
        .expect("stopped");
    let state = served
        .unasked(own(), "wait_for_threads", json!({"threads": [led]}))
        .expect("waited");
    assert!(state.contains(&format!("{led}: done")), "{state}");
    let why = served.unasked(own(), "close_thread", json!({"thread": served.thread}));
    assert!(why.expect_err("not its own").contains("only lead threads you started"));
    served
        .unasked(own(), "close_thread", json!({"thread": led}))
        .expect("closed");
    assert!(
        served
            .others()
            .iter()
            .all(|agent| *agent.thread.id().to_string() != led)
    );

    let handed = served.dir.path().join("handed");
    let made = std::process::Command::new("/usr/bin/mkfifo").arg(&handed).status();
    assert!(made.expect("runs").success());
    // Open for writing too, as macOS may lose the end of a pipe that is closed as soon as it opened.
    let handed = std::fs::OpenOptions::new().read(true).write(true).open(handed);
    let mut handed = std::io::BufReader::new(handed.expect("the pipe"));
    let (tell, taken) = channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        tell.send(std::io::BufRead::read_line(&mut handed, &mut line).map(|_| line))
    });
    let task = json!({"agent": "claude", "summary": "The tests are missing."});
    served.unasked(own(), "hand_over", task).expect("handed over");
    assert_eq!(handover::handed_to(&served.thread), None, "nobody took it yet");
    let again = || json!({"agent": "claude", "summary": "Again."});
    let twice = served.unasked(own(), "hand_over", again());
    assert!(twice.expect_err("on its way").contains("already handed over"));
    let heard = taken.recv_timeout(WAIT).expect("the next agent gets the task");
    assert_eq!(
        heard.expect("read"),
        "handed
"
    );
    assert!(served.unasked(own(), "hand_over", again()).is_err(), "only once");

    let folder = served.folder.as_path();
    assert!(super::permits().allows(folder, Permit::Agents));
    let since = super::taken_back(&served.hub);
    super::forget(&served.hub, 0).expect("written");
    super::allow(&served.hub, since, |permits| permits.allow(folder, Permit::Read));
    assert!(super::permits().is_empty(), "asked for before all was taken back");
}

#[test]
fn an_open_app_carries_out_what_needs_the_window_until_it_closes() {
    let served = Served::new("tools-app");
    let own = || served.inside(&served.thread);
    let open = || json!({"url": "http://localhost:5173"});
    let (app, heard) = served.app(|_| Content::of(&Outcome::text("the page")).expect("serializes"));
    assert_eq!(served.unasked(own(), "browser_open", open()), Ok("the page".to_owned()));
    let Ok(Errand::Carry(carried)) = heard.recv_timeout(WAIT) else {
        panic!("the app hears the call");
    };
    assert_eq!(
        (carried.agent, carried.project),
        (served.thread.clone(), served.folder.clone())
    );
    drop(app);
    served.clients.recv_timeout(WAIT).expect("the app left");
    let why = served.unasked(own(), "browser_open", open()).expect_err("closed again");
    assert!(why.contains("not open now"), "{why}");
}

#[test]
fn an_agent_outside_is_asked_about_in_the_app_and_never_let_through_without_one() {
    let served = Served::new("tools-outside");
    let why = served
        .unasked(served.outside(), "ci_status", json!({}))
        .expect_err("nobody to ask");
    assert!(why.contains("not open now"), "{why}");
    let (_app, heard) = served.app(|_| Content::of(&Verdict::No).expect("serializes"));
    let why = served
        .unasked(served.outside(), "ci_status", json!({}))
        .expect_err("refused");
    assert!(why.contains("did not allow"), "{why}");
    assert!(matches!(heard.recv_timeout(WAIT), Ok(Errand::Ask(ask)) if ask.always && ask.project == served.folder));

    let elsewhere = Hello {
        folder: std::env::temp_dir(),
        ..served.outside()
    };
    let why = served
        .unasked(elsewhere, "workspaces", json!({}))
        .expect_err("not a project");
    assert!(why.contains("is not open as a trusted project"), "{why}");
}

#[test]
fn a_site_is_asked_for_in_the_thread_while_the_call_runs_and_allowed_once_for_that_agent() {
    let served = Served::new("tools-site");
    let (tell, carried) = channel();
    let (finish, finished) = channel::<()>();
    let finished = Mutex::new(finished);
    let (_app, _heard) = served.app(move |errand| {
        if let Errand::Carry(carry) = errand {
            tell.send(carry.id.clone()).expect("the test listens");
            finished.lock_ignoring_poison().recv().expect("the test goes on");
        }
        Content::of(&Outcome::text("opened")).expect("serializes")
    });
    let url = json!({"url": "https://shop.example"});
    let (opened, _) = served.calls(served.inside(&served.thread), "browser_open", url);
    let errand = carried.recv_timeout(WAIT).expect("carried");
    let site = |agent: &str, origin: &str, errand: Option<&str>| {
        let (hub, agent, origin) = (Arc::clone(&served.hub), agent.to_owned(), origin.to_owned());
        let errand = errand.map(str::to_owned);
        let asked = std::thread::spawn(move || super::errand::site(&hub, &agent, &origin, errand.as_deref()));
        move || asked.join().expect("answers")
    };
    let shop = "https://shop.example";
    assert!(
        site("nobody", shop, Some(&errand))().is_err(),
        "an agent that never called"
    );
    assert!(site(&served.thread, shop, None)().is_err(), "only looked up");
    assert!(
        site(&served.thread, shop, Some("another"))().is_err(),
        "a call that ended"
    );
    assert_eq!(served.pending(), None);

    let (_follower, cards) = served.cards();
    let asked = site(&served.thread, shop, Some(&errand));
    let answer = Command::AnswerPermission {
        request: cards.recv_timeout(WAIT).expect("a card").request_id,
        answer: ONCE,
    };
    sessions::command(served.hub.agents(), served.session, answer);
    assert_eq!(asked(), Ok(()));
    assert_eq!(site(&served.thread, shop, None)(), Ok(()), "not asked again");

    let (_follower, cards) = served.cards();
    let asked = site(&served.thread, "https://other.example", Some(&errand));
    cards.recv_timeout(WAIT).expect("a card");
    finish.send(()).expect("the app waits");
    assert_eq!(
        words(opened.recv_timeout(WAIT).expect("an answer")),
        Ok("opened".to_owned())
    );
    assert!(asked().is_err(), "the question ends with its call");
    assert_eq!(served.pending(), None);
}

#[test]
fn an_upload_is_asked_for_every_time_and_names_site_and_files() {
    let served = Served::new("tools-upload");
    let (tell, carried) = channel();
    let (finish, finished) = channel::<()>();
    let finished = Mutex::new(finished);
    let (_app, _heard) = served.app(move |errand| {
        if let Errand::Carry(carry) = errand {
            tell.send(carry.id.clone()).expect("the test listens");
            finished.lock_ignoring_poison().recv().expect("the test goes on");
        }
        Content::of(&Outcome::text("uploaded")).expect("serializes")
    });
    let call = json!({"element": "e1", "paths": ["a.png"]});
    let (uploaded, _) = served.calls(served.inside(&served.thread), "browser_upload", call);
    let errand = carried.recv_timeout(WAIT).expect("carried");
    let upload = |errand: &str| {
        let (hub, agent, errand) = (Arc::clone(&served.hub), served.thread.clone(), errand.to_owned());
        let files = ["a.png".to_owned()];
        let asked =
            std::thread::spawn(move || super::errand::upload(&hub, &agent, "https://shop.example", &files, &errand));
        move || asked.join().expect("answers")
    };
    assert!(upload("another")().is_err(), "a call that ended");
    assert_eq!(served.pending(), None);
    let agree = || {
        let (_follower, cards) = served.cards();
        let asked = upload(&errand);
        let card = cards.recv_timeout(WAIT).expect("a card");
        assert!(format!("{card:?}").contains("https://shop.example"), "{card:?}");
        assert!(format!("{card:?}").contains("a.png"), "{card:?}");
        let answer = Command::AnswerPermission {
            request: card.request_id,
            answer: ONCE,
        };
        sessions::command(served.hub.agents(), served.session, answer);
        assert_eq!(asked(), Ok(()));
    };
    agree();
    agree();
    finish.send(()).expect("the app waits");
    let told = words(uploaded.recv_timeout(WAIT).expect("an answer"));
    assert_eq!(told, Ok("uploaded".to_owned()));
}

#[test]
fn a_commit_takes_only_the_files_the_user_was_shown() {
    let served = Served::new("tools-moved");
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        let ran = git.args(args).current_dir(&served.folder).output().expect("runs");
        assert!(ran.status.success(), "{ran:?}");
        String::from_utf8_lossy(&ran.stdout).into_owned()
    };
    git(&["init", "-q"]);
    std::fs::write(served.folder.join("a.txt"), "a").expect("written");
    let message = json!({"message": "Add a"});
    let changing = |file: &str, text: &str| {
        let (heard, _) = served.calls(served.inside(&served.thread), "commit", message.clone());
        let card = served.card();
        std::fs::write(served.folder.join(file), text).expect("written");
        let answer = Command::AnswerPermission {
            request: card.request_id,
            answer: ONCE,
        };
        sessions::command(served.hub.agents(), served.session, answer);
        let why = words(heard.recv_timeout(WAIT).expect("an answer")).expect_err("the files changed");
        assert!(why.contains("changed while the user was asked"), "{file}: {why}");
    };
    changing("b.txt", "b");
    changing("a.txt", "another a");
    assert!(git(&["status", "--porcelain"]).contains("?? a.txt"));

    let long = json!({"command": "x".repeat(5000)});
    let why = served.unasked(served.inside(&served.thread), "run_in_terminal", long);
    assert!(why.expect_err("too long").contains("script file"));
}

#[test]
fn a_session_that_ends_ends_its_question() {
    let served = Served::new("tools-ends");
    let (heard, _) = served.calls(
        served.inside(&served.thread),
        "run_in_terminal",
        json!({"command": "touch ran.txt"}),
    );
    served.card();
    sessions::end(served.hub.agents(), served.session, &local());
    let told = words(heard.recv_timeout(WAIT + Duration::from_secs(1)).expect("an answer"));
    assert!(told.is_err() && !served.folder.join("ran.txt").exists(), "{told:?}");
}
