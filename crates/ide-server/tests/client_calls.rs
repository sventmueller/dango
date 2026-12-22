//! What a Mac client sends under ids of its own runs once (docs/phase-29.md, E424, E428), the sessions come in one
//! list, a sign of life names the server's instance, and a call the server cannot read is answered as such (E434).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use ide_server::factory::{Answer, Factory};
use ide_server::{AskError, Client, Hub, SessionOutcome, TabOpening};
use ide_session::{AgentPath, Command, Launch, Prompt, Reply as SessionReply, UserChoices};
use ide_wire::capability::ORDERS;
use ide_wire::{
    Call, ClientKind, Content, Earlier, Endpoint, Event, Hello, Incoming, Message, NewWorkspace, Reply, TabEntry,
    TerminalProgram, TerminalSpec,
};

const WAIT: Duration = Duration::from_secs(10);

fn server(name: &str) -> (ide_core::testing::Scratch, Endpoint) {
    let dir = ide_core::testing::Scratch::new(name);
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
    (dir, endpoint)
}

/// A `claude` that answers `initialize` and then reads on without answering.
fn claude(dir: &Path) -> Launch {
    let init = r#"{"type":"control_response","response":{"subtype":"success","request_id":"req-1","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}"#;
    std::fs::write(dir.join("init.json"), format!("{init}\n")).unwrap();
    let script = dir.join("claude");
    let body = format!(
        "#!/bin/sh\nread -r init\ncat \"{}\"\ncat > /dev/null\n",
        dir.join("init.json").display()
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let mut launch = Launch::new(AgentPath::claude(script), dir, env, UserChoices::default());
    launch.trusted = true;
    launch
}

fn answered<T: std::fmt::Debug>(outcome: SessionOutcome<T>) -> T {
    match outcome {
        SessionOutcome::Answered(answer) => answer,
        other => panic!("no answer: {other:?}"),
    }
}

#[test]
fn a_start_and_a_prompt_sent_twice_under_one_id_run_once() {
    let (dir, endpoint) = server("srv-once");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let launch = claude(dir.path()).portable().unwrap();
    let session = answered(client.start_once("start-1", &launch, WAIT)).unwrap();
    let again = answered(client.start_once("start-1", &launch, WAIT)).unwrap();
    assert_eq!(again, session, "a repeated start joins the first");
    let listed = client.session_list(WAIT).unwrap().sessions;
    assert_eq!(listed.iter().map(|entry| entry.id).collect::<Vec<_>>(), [session]);
    assert!(!listed[0].parked);

    let send = Command::Send(Prompt::new("hello"));
    let SessionReply::Sent(Ok(turn)) = answered(client.command_once(session, "p-1", &send, WAIT)) else {
        panic!("the prompt is taken");
    };
    let SessionReply::Sent(Ok(repeated)) = answered(client.command_once(session, "p-1", &send, WAIT)) else {
        panic!("the repeat hears the first answer");
    };
    assert_eq!(repeated, turn);
    let SessionReply::Sent(Ok(next)) = answered(client.command_once(session, "p-2", &send, WAIT)) else {
        panic!("another id is another prompt");
    };
    assert_eq!(
        next.get(),
        turn.get() + 1,
        "the repeat did not queue a prompt of its own"
    );
    let SessionReply::Delivery(_) = answered(client.command_once(session, "d", &Command::Delivery(turn), WAIT)) else {
        panic!("where the prompt stands is told");
    };

    assert!(
        matches!(
            client.command_once(session + 1, "x", &Command::State, WAIT),
            SessionOutcome::Absent
        ),
        "a session the server does not run is absent, not unanswered"
    );
}

/// The one session's feed opened under `key`.
fn opened(client: &Client, session: u64, key: &str) -> ide_session::OpenedFeed {
    match answered(client.command_once(session, key, &Command::Open(key.into()), WAIT)) {
        SessionReply::Opened(Some(opened)) => *opened,
        other => panic!("a running session opens a feed: {other:?}"),
    }
}

#[test]
fn one_call_opens_a_feed_with_everything_and_one_reads_every_feed() {
    let (dir, endpoint) = server("srv-reads");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let launch = claude(dir.path()).portable().unwrap();
    let session = answered(client.start_once("start-1", &launch, WAIT)).unwrap();

    let first = opened(&client, session, "tab-1");
    assert!(first.offered.offer.is_some() && first.offered.settings.is_none());
    let mut mirror = ide_session::Mirror::default();
    assert!(mirror.lay(first.first).unwrap().is_redraw());
    let again = opened(&client, session, "tab-1");
    assert_eq!(again.subscriber, first.subscriber, "the key finds its feed");
    let second = opened(&client, session, "tab-2");

    let (generation, _) = mirror.at().expect("a copy with its mark");
    let ask = |subscriber, whole, generation| ide_session::FeedAsk {
        subscriber,
        whole,
        generation,
    };
    let read = Command::Read(vec![
        ask(first.subscriber, true, generation),
        ask(second.subscriber, false, generation),
    ]);
    let SessionReply::Read(read) = answered(client.command_once(session, "r", &read, WAIT)) else {
        panic!("a read answers for every feed");
    };
    assert_eq!(read.state.kind, first.state.kind);
    let found: Vec<_> = (read.feeds.iter()).map(|(id, taken)| (*id, taken.is_some())).collect();
    assert_eq!(found, [(first.subscriber, true), (second.subscriber, true)]);
    let stale = Command::Read(vec![ask(second.subscriber, false, generation.wrapping_add(1))]);
    let SessionReply::Read(read) = answered(client.command_once(session, "g", &stale, WAIT)) else {
        panic!("a read answers for every feed");
    };
    assert!(
        read.feeds[0].1.is_none(),
        "a number from another generation names no feed (E473)"
    );
}

#[test]
fn a_sign_of_life_names_the_instance_and_a_call_the_server_cannot_read_is_answered() {
    let (_dir, endpoint) = server("srv-ping");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    assert_eq!(client.ping(WAIT).unwrap(), client.welcome().instance);
    assert!(client.session_list(WAIT).unwrap().sessions.is_empty());

    let mut stream = endpoint.connect().unwrap();
    let hello = Message::Call {
        id: 1,
        call: Call::Hello(Hello::new(ClientKind::Mac, "1")),
    };
    stream.write_all(&hello.to_frame().unwrap()).unwrap();
    let future = br#"{"jsonrpc":"2.0","id":2,"method":"from/the_future"}"#;
    stream.write_all(&ide_process::framing::frame(future)).unwrap();
    stream
        .write_all(
            &Message::Call {
                id: 3,
                call: Call::Ping,
            }
            .to_frame()
            .unwrap(),
        )
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut read = || loop {
        let body = ide_process::framing::read(&mut reader).unwrap().unwrap();
        if let Incoming::Reply { id, reply } = Incoming::read(&body) {
            break (id, reply.0);
        }
    };
    assert!(matches!(read(), (1, Ok(_))));
    // A sign of life may overtake the refusal (E471).
    let answers = [read(), read()];
    assert!(
        (answers.iter()).any(|(id, reply)| *id == 2 && matches!(reply, Err(why) if why.is(ide_wire::refusal::UNKNOWN)))
    );
    assert!(
        answers.iter().any(|(id, reply)| *id == 3 && reply.is_ok()),
        "the connection goes on"
    );
}

#[test]
fn a_server_tells_what_became_of_a_call_under_its_id_alone() {
    let (dir, endpoint) = server("srv-after");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let start = after("session/start", "start-1");
    let unheard = |asked: Result<Reply, AskError>| matches!(asked, Err(AskError::Refused(why)) if why.is(ide_wire::refusal::UNHEARD));
    assert!(unheard(client.ask(start.clone(), WAIT)), "never heard of (E469)");
    let launch = claude(dir.path()).portable().unwrap();
    let session = answered(client.start_once("start-1", &launch, WAIT)).unwrap();
    assert_eq!(client.ask(start, WAIT), Ok(Reply::Started { session }), "what it got");

    let prompt = |once: &str| after("session/send", once);
    assert!(unheard(client.ask(prompt("p-1"), WAIT)));
    let sent = answered(client.command_once(session, "p-1", &Command::Send(Prompt::new("hello")), WAIT));
    let SessionReply::Sent(Ok(turn)) = sent else {
        panic!("the prompt is taken: {sent:?}");
    };
    let Ok(Reply::Answer(Some(told))) = client.ask(prompt("p-1"), WAIT) else {
        panic!("the answer the prompt got");
    };
    assert!(matches!(
        told.read().unwrap(),
        SessionReply::Sent(Ok(again)) if again == turn
    ));
    assert!(unheard(client.ask(prompt("p-2"), WAIT)));
    let opens_itself = after("tab/open", "start-1");
    assert!(unheard(client.ask(opens_itself, WAIT)), "the call is sent again");
}

fn after(method: &str, once: &str) -> Call {
    Call::After(Earlier {
        method: method.into(),
        once: once.into(),
    })
}

/// A terminal in `dir` that runs until it is closed.
fn cat(dir: &Path) -> TerminalSpec {
    TerminalSpec {
        program: TerminalProgram::Command {
            program: "/bin/cat".into(),
            args: Vec::new(),
        },
        cwd: dir.to_path_buf(),
        columns: 80,
        rows: 24,
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        shell_integration: false,
        ssh_integration: false,
        scrollback: 100,
        name: None,
    }
}

/// The id of a workspace of `folder`, which is made.
fn workspace(client: &Client, folder: &Path, trust: bool) -> String {
    let new = NewWorkspace {
        folder: folder.to_path_buf(),
        name: None,
        make_folder: true,
        trust,
    };
    match client.call(Call::CreateWorkspace(new), WAIT).unwrap() {
        Reply::Workspace(entry) => entry.id,
        other => panic!("not made: {other:?}"),
    }
}

#[test]
fn a_tab_closed_from_elsewhere_stays_closed_when_the_call_that_opened_it_comes_again() {
    let (dir, endpoint) = server("srv-once-tab");
    let folder = dir.path().canonicalize().unwrap().join("app");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let workspace = workspace(&client, &folder, true);
    let open = |client: &Client, once: &str| {
        let opening = TabOpening::Terminal {
            spec: Some(cat(&folder)),
        };
        answered(client.open_tab(once, &workspace, opening, None, None, WAIT))
    };
    let tab = open(&client, "k-1");
    assert!(tab.runs());
    assert_eq!(client.ask(after("tab/open", "k-1"), WAIT), Ok(Reply::Tab(tab.clone())));

    let elsewhere = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    elsewhere.close_tab(&tab.id, WAIT).unwrap();
    assert_eq!(open(&client, "k-1"), tab, "the answer of the first time");
    assert_eq!(client.ask(after("tab/open", "k-1"), WAIT), Ok(Reply::Tab(tab.clone())));
    assert!(client.tabs(Some(&workspace), WAIT).unwrap()[0].tabs.is_empty());
    let Ok(Reply::Terminals(list)) = client.ask(Call::Terminals, WAIT) else {
        panic!("no terminals");
    };
    assert!(list.terminals.iter().all(|terminal| Some(terminal.id) != tab.terminal));
}

#[test]
fn a_tab_that_runs_no_more_starts_again_under_the_id_of_the_call_that_opened_it() {
    let (dir, endpoint) = server("srv-once-tab-again");
    let folder = dir.path().canonicalize().unwrap().join("app");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let (tell, changes) = std::sync::mpsc::channel();
    client.on_event(move |event| {
        if matches!(event, Some(Event::TabsChanged { .. })) {
            let _ = tell.send(());
        }
    });
    let workspace = workspace(&client, &folder, true);
    let open = || {
        let opening = TabOpening::Terminal {
            spec: Some(cat(&folder)),
        };
        answered(client.open_tab("k-1", &workspace, opening, None, None, WAIT))
    };
    let end = |tab: &TabEntry| {
        let id = tab.terminal.unwrap();
        client.call(Call::CloseTerminal { id }, WAIT).unwrap();
        while client.tabs(Some(&workspace), WAIT).unwrap()[0].tabs[0].runs() {
            changes.recv_timeout(WAIT).expect("the tab's end is news");
        }
    };
    let first = open();
    end(&first);
    let unheard = |method| matches!(client.ask(after(method, "k-1"), WAIT), Err(AskError::Refused(why)) if why.is(ide_wire::refusal::UNHEARD));
    assert!(
        unheard("tab/open"),
        "what it answered holds no more, so it is sent again"
    );
    assert!(unheard("tab/start"), "an id belongs to its method");
    let again = open();
    assert_eq!(again.id, first.id);
    assert!(again.runs() && again.terminal != first.terminal);
    end(&again);
    let started = answered(client.start_tab("k-2", &first.id, None, WAIT));
    assert_eq!(
        open().terminal,
        started.terminal,
        "it runs as another terminal than the one the call's answer names"
    );
    client.close_tab(&first.id, WAIT).unwrap();
}

#[test]
fn a_terminal_opens_in_no_folder_the_server_lists_as_untrusted() {
    let (dir, endpoint) = server("srv-terminal-trust");
    let folder = dir.path().canonicalize().unwrap().join("loose");
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    let id = workspace(&client, &folder, false);
    let open = |once: &str| {
        let call = Call::OpenTerminal {
            spec: cat(&folder),
            once: once.into(),
        };
        client.ask(call, WAIT)
    };
    assert!(matches!(open("t-1"), Err(AskError::Refused(why)) if why.is(ide_wire::refusal::UNTRUSTED)));
    client.call(Call::TrustWorkspace { id, trusted: true }, WAIT).unwrap();
    let Ok(Reply::Terminal(opened)) = open("t-1") else {
        panic!("a trusted folder runs it, under the id that was refused as well");
    };
    client.call(Call::CloseTerminal { id: opened.id }, WAIT).unwrap();
}

#[test]
fn a_terminal_asked_for_again_over_a_new_connection_is_the_first_one() {
    let (dir, endpoint) = server("srv-once-terminal");
    let spec = cat(dir.path());
    let client = Client::connect(&endpoint, ClientKind::Cli, "1").unwrap();
    let first = answered(client.open_terminal("t-1", spec.clone(), WAIT));
    assert_ne!(first.pid, 0);
    drop(client);

    let client = Client::connect(&endpoint, ClientKind::Cli, "1").unwrap();
    let told = client.ask(after("terminal/open", "t-1"), WAIT);
    assert_eq!(told, Ok(Reply::Terminal(first)));
    assert_eq!(answered(client.open_terminal("t-1", spec.clone(), WAIT)), first);
    let broken = TerminalSpec {
        cwd: dir.path().join("missing"),
        program: TerminalProgram::Command {
            program: dir.path().join("missing/program"),
            args: Vec::new(),
        },
        ..spec.clone()
    };
    assert!(matches!(
        client.open_terminal("t-2", broken, WAIT),
        SessionOutcome::Refused(_)
    ));
    let second = answered(client.open_terminal("t-2", spec, WAIT));
    assert_ne!(
        second.id, first.id,
        "one that did not start may come again under its id"
    );
    for id in [first.id, second.id] {
        client.call(Call::CloseTerminal { id }, WAIT).unwrap();
    }
}

/// A factory that counts the calls it takes and answers each with its number, or none while it is `closed`.
#[derive(Default)]
struct Counting {
    taken: AtomicU64,
    closed: AtomicBool,
}

impl Factory for Counting {
    fn call(&self, _call: ide_leitstand::wire::Call, answer: Answer) {
        if self.closed.load(Ordering::SeqCst) {
            return answer(None);
        }
        let number = self.taken.fetch_add(1, Ordering::SeqCst) + 1;
        answer(Content::of(&number).ok());
    }

    fn client_left(&self, _client: u64) {}
}

#[test]
fn a_call_that_changes_an_order_reaches_the_factory_once_per_id_and_a_read_every_time() {
    use ide_leitstand::wire::Call as FactoryCall;
    let dir = ide_core::testing::Scratch::new("srv-once-orders");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    let hub = Hub::new("9.9.9", |_| {});
    let factory = Arc::new(Counting::default());
    hub.set_factory(factory.clone());
    ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
    let abort = |once: &str| FactoryCall::Command {
        root: "/w".into(),
        command: ide_leitstand::Command::Abort(ide_factory::OrderId("o-1".into())),
        once: once.into(),
    };
    let number = |client: &Client, call: &FactoryCall| -> SessionOutcome<u64> {
        match client.addon_once(ORDERS, call, WAIT) {
            SessionOutcome::Answered(answer) => SessionOutcome::Answered(answer.read().unwrap()),
            SessionOutcome::Absent => SessionOutcome::Absent,
            other => panic!("no answer: {other:?}"),
        }
    };
    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    factory.closed.store(true, Ordering::SeqCst);
    assert_eq!(number(&client, &abort("c-1")), SessionOutcome::Absent);
    factory.closed.store(false, Ordering::SeqCst);
    assert_eq!(
        number(&client, &abort("c-1")),
        SessionOutcome::Answered(1),
        "what the factory did not take may come again"
    );
    drop(client);

    let client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
    assert_eq!(number(&client, &abort("c-1")), SessionOutcome::Answered(1));
    let told = client.ask(after("orders/command", "c-1"), WAIT);
    assert_eq!(told, Ok(Reply::Answer(Content::of(&1).ok())));
    assert_eq!(number(&client, &abort("c-2")), SessionOutcome::Answered(2));
    assert_eq!(number(&client, &FactoryCall::Running), SessionOutcome::Answered(3));
    assert_eq!(number(&client, &FactoryCall::Running), SessionOutcome::Answered(4));
}
