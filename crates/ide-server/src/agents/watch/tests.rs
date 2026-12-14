use std::collections::HashMap;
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
        watches: HashMap::new(),
        parked: HashMap::new(),
        checkpoints: HashMap::new(),
        hub,
        jobs,
        notifier: Arc::new(Mutex::new(notifier)),
        finishes: Arc::default(),
        login: None,
        generation: 0,
        numbered: Arc::default(),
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
    assert!(!wake(&mut book, session));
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
fn a_released_session_that_cannot_start_again_is_gone() {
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
    let parked = Parked { launch: launch.clone() };
    assert_eq!(parked.session_id().as_deref(), Some("agent-session"));
    assert!(parked.thread().is_none());
    book.parked.insert(session, parked);
    book.launches.insert(session, launch);
    assert!(!wake(&mut book, session));
    assert!(book.parked.is_empty());
    assert!(book.launches.is_empty());
    assert!(book.registry.ids().is_empty());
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

    assert!(wake(&mut book, session));
    assert!(book.parked.is_empty());
    assert_eq!(book.registry.ids(), vec![session]);
    assert!(book.keepers.contains_key(&session));
    assert!(book.launches.contains_key(&session));
    book.registry.remove(session);
}
