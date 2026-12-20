use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

use ide_agent_host::notify::{Notice, Notifier};
use ide_process::Supervisor;
use ide_session::{AgentPath, Launch, PortableLaunch, Registry, SessionId, UserChoices, UserRule};

use super::*;
use crate::Hub;

/// A notifier that keeps the key and title of each notice.
#[derive(Default)]
struct Told(Mutex<Vec<(String, String)>>);

impl Notifier for Told {
    fn post(&self, notice: &Notice) {
        self.0.lock().unwrap().push((notice.key.clone(), notice.title.clone()));
    }
}

fn book(hub: Weak<Hub>, told: &Arc<Told>) -> (Book, Arc<super::super::Queue>) {
    let inbox = Arc::new(super::super::Queue::default());
    let jobs = super::super::Poster::of(&inbox);
    let notifier: Arc<dyn Notifier> = told.clone();
    let book = Book {
        registry: Registry::new(Supervisor::global().clone(), Arc::new(|_: SessionId| {}))
            .numbered_after(ide_wire::SERVER_SESSIONS),
        keepers: HashMap::new(),
        followers: HashMap::new(),
        launches: HashMap::new(),
        vouched: HashSet::new(),
        watches: HashMap::new(),
        parked: HashMap::new(),
        checkpoints: HashMap::new(),
        finishing: HashMap::new(),
        closing: HashMap::new(),
        choices: HashMap::new(),
        hub,
        jobs,
        notifier: Arc::new(Mutex::new(notifier)),
        finishes: Arc::default(),
        login: None,
        generation: 0,
        numbered: Arc::default(),
        kept: Arc::default(),
        listed: Arc::default(),
    };
    (book, inbox)
}

/// An ACP agent in `dir` whose process never answers, so its session neither ends nor gets an id of its own.
fn silent(dir: &std::path::Path, program: &str) -> PortableLaunch {
    let mut agent = ide_acp::Launch::new(
        "acp-test-agent",
        "Test Agent",
        program,
        vec!["60".into()],
        vec![("PATH".to_string(), "/usr/bin:/bin".to_string())],
        dir,
    );
    agent.trusted = true;
    let mut launch = Launch::new(AgentPath::Acp(Box::new(agent)), dir, Vec::new(), UserChoices::default());
    launch.trusted = true;
    launch.portable().expect("an ACP agent crosses")
}

fn start(book: &mut Book, portable: PortableLaunch) -> SessionId {
    let launch = super::super::asking::launch(portable.clone(), &book.hub, &mut book.login).unwrap();
    let session = book.registry.start(launch, Box::new(UserRule)).unwrap();
    book.launches.insert(session, portable);
    book.vouched.insert(session);
    keep(book, session);
    session
}

#[test]
fn a_session_the_server_does_not_run_is_neither_told_nor_parked_nor_woken() {
    let hub = Hub::new("9.9.9", |_| {});
    let told = Arc::new(Told::default());
    let (mut book, _inbox) = book(Arc::downgrade(&hub), &told);
    let session = SessionId::new(ide_wire::SERVER_SESSIONS + 1);
    observe(&mut book, session);
    settled(&mut book, session, 0);
    tell(&book, session, Notice::finished);
    assert!(!releasable(&book, session));
    park(&mut book, session);
    assert_eq!(wake(&mut book, session), Ok(()), "nothing to start");
    assert!(book.registry.ids().is_empty());
    consider_parking(&mut book);
    assert!(told.0.lock().unwrap().is_empty());
    assert!(book.parked.is_empty() && book.watches.is_empty());
}

#[test]
fn without_the_hub_nothing_is_told() {
    let told = Arc::new(Told::default());
    let (book, _inbox) = book(Weak::new(), &told);
    tell(&book, SessionId::new(1), Notice::waits);
    assert!(told.0.lock().unwrap().is_empty());
}

#[test]
fn a_released_session_that_cannot_start_again_stays_released() {
    let dir = ide_core::testing::Scratch::new("server-wake-missing");
    let told = Arc::new(Told::default());
    let (mut book, _inbox) = book(Weak::new(), &told);
    let session = SessionId::new(ide_wire::SERVER_SESSIONS + 1);
    let mut launch = silent(dir.path(), "/bin/sleep");
    launch.resume = Some("agent-session".into());
    let missing = dir.path().join("nowhere");
    if let PortablePath::Acp(agent) = &mut launch.path {
        agent.program = missing;
    }
    let parked = Parked {
        launch: launch.clone(),
        offer: None,
        settings: None,
    };
    assert_eq!(parked.session_id().as_deref(), Some("agent-session"));
    assert!(parked.thread().is_none());
    book.parked.insert(session, parked);
    book.launches.insert(session, launch);
    assert_eq!(wake(&mut book, session), Err(Refusal::of(refusal::NOT_WOKEN)));
    assert!(
        book.parked.contains_key(&session),
        "it keeps its thread and is not lost"
    );
    assert!(book.launches.contains_key(&session));
    assert!(book.registry.ids().is_empty());
    assert!(wake(&mut book, session).is_err(), "each turn tries again");
    assert!(book.parked.contains_key(&session));
}

#[test]
fn a_session_without_a_mac_client_is_told_parked_and_woken_under_its_id() {
    let dir = ide_core::testing::Scratch::new("server-watch");
    let hub = Hub::new("9.9.9", |_| {});
    let told = Arc::new(Told::default());
    let (mut book, _inbox) = book(Arc::downgrade(&hub), &told);
    let session = start(&mut book, silent(dir.path(), "/bin/sleep"));
    assert!(book.keepers.contains_key(&session));

    tell(&book, session, Notice::waits);
    let notices = told.0.lock().unwrap().clone();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].0, format!("server-session-{}", session.get()));
    assert!(!notices[0].1.is_empty(), "an untitled thread is named by its folder");

    observe(&mut book, session);
    assert!(book.watches.contains_key(&session));
    settled(&mut book, session, u64::MAX);
    assert!(
        !releasable(&book, session),
        "a session without its agent's id cannot be resumed"
    );
    consider_parking(&mut book);
    assert!(book.parked.is_empty());
    assert_eq!(book.registry.ids(), vec![session]);

    park(&mut book, session);
    assert!(book.registry.ids().is_empty());
    assert!(!book.keepers.contains_key(&session));
    let parked = book.parked.get(&session).unwrap();
    assert_eq!(parked.session_id(), None);
    assert!(parked.thread().is_some());

    assert_eq!(wake(&mut book, session), Ok(()));
    assert!(book.parked.is_empty());
    assert_eq!(book.registry.ids(), vec![session]);
    assert!(book.keepers.contains_key(&session));
    assert!(book.launches.contains_key(&session));
    book.registry.remove(session);
}

#[test]
fn a_released_session_starts_again_with_no_more_trust_than_its_folder_has_by_then() {
    let dir = ide_core::testing::Scratch::new("server-wake-untrusted");
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = hub.tabs().list_for_test(dir.path(), true);
    let told = Arc::new(Told::default());
    let (mut book, _inbox) = book(Arc::downgrade(&hub), &told);
    let session = SessionId::new(ide_wire::SERVER_SESSIONS + 1);
    book.registry =
        Registry::new(Supervisor::global().clone(), Arc::new(|_: SessionId| {})).numbered_after(session.get());
    let mut launch = crate::cloud::snapshot::tests::claude_stand_in(dir.path());
    launch.resume = Some("agent-session".into());
    let parked = Parked {
        launch,
        offer: None,
        settings: None,
    };
    book.parked.insert(session, parked);
    let client = crate::tabs::owned::Asker::client();
    hub.tabs().set_trusted(&workspace, false, &client).unwrap();
    assert!(wake(&mut book, session).is_err_and(|why| why.is(refusal::UNTRUSTED)));
    assert!(book.parked.contains_key(&session), "its thread stays");
    assert!(book.registry.ids().is_empty(), "no agent starts");
    hub.tabs().let_run_for_test(dir.path());
    assert_eq!(wake(&mut book, session), Ok(()));
    assert!(!book.launches[&session].trusted);
    book.registry.remove(session);
}

#[test]
fn a_released_session_keeps_what_its_agent_offered() {
    let dir = ide_core::testing::Scratch::new("server-park-offer");
    let told = Arc::new(Told::default());
    let (mut book, _inbox) = book(Weak::new(), &told);
    let (woke, batches) = std::sync::mpsc::channel();
    book.registry = Registry::new(
        Supervisor::global().clone(),
        Arc::new(move |_: SessionId| {
            let _ = woke.send(());
        }),
    )
    .numbered_after(ide_wire::SERVER_SESSIONS);
    let session = start(&mut book, crate::cloud::snapshot::tests::claude_stand_in(dir.path()));
    let offered = |book: &mut Book| {
        book.registry.flush(session);
        let driver = book.registry.get_mut(session).expect("runs");
        matches!(driver.apply(Command::Offer), SessionReply::Offer(Some(_)))
    };
    while !offered(&mut book) {
        (batches.recv_timeout(std::time::Duration::from_secs(10))).expect("Claude's initialize was not heard");
    }
    park(&mut book, session);
    let parked = book.parked.get(&session).expect("released");
    assert!(parked.offer().is_some(), "the picker shows while it sleeps");
    assert!(parked.settings().is_none(), "Claude lists no ACP settings");
}

#[test]
fn a_client_releases_a_session_only_without_background_tasks_and_other_clients() {
    for (tasks, busy) in [
        (
            r#"[{"task_id":"a1","task_type":"local_agent","description":"review"}]"#,
            true,
        ),
        ("[]", false),
    ] {
        let dir = ide_core::testing::Scratch::new("server-background-work");
        let told = Arc::new(Told::default());
        let (mut book, _inbox) = book(Weak::new(), &told);
        let (woke, batches) = std::sync::mpsc::channel();
        book.registry = Registry::new(
            Supervisor::global().clone(),
            Arc::new(move |_: SessionId| {
                let _ = woke.send(());
            }),
        )
        .numbered_after(ide_wire::SERVER_SESSIONS);
        let launch = crate::cloud::snapshot::tests::claude_stand_in(dir.path());
        let frames = dir.path().join("init.json");
        // No shell stays behind, so the stand-in's own processes count as no work; its output stays open, as closing
        // it ends the session.
        let script = format!(
            "#!/bin/sh\nread -r init\ncat \"{}\"\nexec cat 3>&1 > /dev/null\n",
            frames.display()
        );
        std::fs::write(dir.path().join("claude"), script).unwrap();
        let mut said = std::fs::read_to_string(&frames).unwrap();
        said.push_str(r#"{"type":"system","subtype":"init","session_id":"s-1","cwd":"/w","model":"m","permissionMode":"default","tools":[],"claude_code_version":"2.1.322"}"#);
        said.push('\n');
        said.push_str(&format!(
            r#"{{"type":"system","subtype":"background_tasks_changed","tasks":{tasks},"session_id":"s-1"}}"#
        ));
        said.push('\n');
        said.push_str(
            r#"{"type":"system","subtype":"informational","content":"all said","level":"info","session_id":"s-1"}"#,
        );
        said.push('\n');
        std::fs::write(&frames, said).unwrap();
        let session = start(&mut book, launch);
        let all_said = |book: &mut Book| {
            book.registry.flush(session);
            let thread = book.registry.get(session).expect("runs").thread();
            !thread.entries(&ide_thread::Lane::Main).is_empty()
        };
        while !all_said(&mut book) {
            (batches.recv_timeout(std::time::Duration::from_secs(10))).expect("the stand-in was not heard");
        }
        let follower = serde_json::from_str(&session.get().to_string()).unwrap();
        for client in [1, 2] {
            book.followers.entry(client).or_default().insert((session, follower));
        }
        assert!(!release(&mut book, session), "another client follows it");
        book.followers.remove(&2);
        let turn = serde_json::from_str(&1.to_string()).unwrap();
        book.finishing.entry(session).or_default().insert(turn);
        assert!(
            !release(&mut book, session),
            "its checkpoint takes the end of a turn in"
        );
        book.finishing.remove(&session);
        assert_eq!(release(&mut book, session), !busy, "{tasks}");
        assert_eq!(book.registry.get(session).is_some(), busy);
        book.registry.remove(session);
    }
}

#[test]
fn a_job_that_fails_ends_its_session_alone() {
    let dir = ide_core::testing::Scratch::new("server-failed-job");
    let told = Arc::new(Told::default());
    let (mut book, inbox) = book(Weak::new(), &told);
    let failed = start(&mut book, silent(dir.path(), "/bin/sleep"));
    let other = start(&mut book, silent(dir.path(), "/bin/sleep"));
    let push = |job: super::super::Queued| assert!(inbox.push(job).is_ok());
    let internal = super::super::Kind::Internal;
    push(super::super::Queued::plain(internal, Box::new(|_| panic!("a job of one session fails"))).of(failed));
    push(super::super::Queued::plain(
        internal,
        Box::new(|_| panic!("a job of no session fails")),
    ));
    let queue = Arc::clone(&inbox);
    push(super::super::Queued::plain(
        internal,
        Box::new(move |_| drop(queue.close())),
    ));
    assert!(!super::super::worker::serve(&inbox, &mut book), "the book stays in use");
    assert_eq!(book.registry.ids(), [other]);
    assert!(!book.launches.contains_key(&failed) && !book.keepers.contains_key(&failed));
    assert!(book.keepers.contains_key(&other));
    book.registry.remove(other);
}
