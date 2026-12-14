use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::time::Duration;

use ide_wire::Reply;

use super::super::queue::{BUSY, Kind, NO_WORKER, Pending, Queued, REQUESTS, UNKNOWN};
use super::super::{Agents, Answer};
use super::*;

const WAIT: Duration = Duration::from_secs(10);

fn reply() -> (Answer, mpsc::Receiver<Reply>) {
    let (tell, heard) = mpsc::channel();
    let answer: Answer = Box::new(move |reply| {
        let _ = tell.send(reply);
    });
    (answer, heard)
}

fn reason(reply: Reply) -> String {
    match reply {
        Reply::Refused { reason } => reason,
        other => panic!("not refused: {other:?}"),
    }
}

/// Holds the registry's thread in a job until the returned sender is dropped.
fn hold(agents: &Agents) -> mpsc::Sender<()> {
    let (release, gate) = mpsc::channel::<()>();
    let (started, running) = mpsc::channel();
    agents.post(Queued::plain(
        Kind::Internal,
        Box::new(move |_| {
            let _ = started.send(());
            let _ = gate.recv();
        }),
    ));
    running.recv_timeout(WAIT).expect("the registry's thread runs");
    release
}

fn sessions(agents: &Agents) -> Reply {
    let (answer, heard) = reply();
    agents.list(answer);
    heard.recv_timeout(WAIT).expect("the list is answered")
}

/// A request that counts how often it ran and answers `Done`.
fn counted(agents: &Agents, kind: Kind, runs: &Arc<AtomicUsize>) -> mpsc::Receiver<Reply> {
    let (answer, heard) = reply();
    let runs = Arc::clone(runs);
    agents.answered(kind, answer, move |_, answer: Pending| {
        runs.fetch_add(1, Ordering::SeqCst);
        answer.send(Reply::Done);
    });
    heard
}

#[test]
fn a_thread_that_does_not_start_refuses_and_the_next_call_starts_one() {
    let mut agents = Agents::new(Weak::new());
    agents.spawner = |_| Err(std::io::Error::other("no thread"));
    assert_eq!(reason(sessions(&agents)), NO_WORKER);
    assert!(agents.worker.lock_ignoring_poison().is_none());

    agents.spawner = thread;
    assert_eq!(sessions(&agents), Reply::Sessions(Vec::new()));
}

#[test]
fn a_job_that_panics_is_answered_once_and_those_behind_it_run_on_a_fresh_book() {
    let agents = Agents::new(Weak::new());
    let release = hold(&agents);
    let (panicked, runs) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (answer, failed) = reply();
    let ran = Arc::clone(&panicked);
    agents.answered(Kind::Request(10), answer, move |_, _answer: Pending| {
        ran.fetch_add(1, Ordering::SeqCst);
        panic!("a job of the agents fails");
    });
    let behind = counted(&agents, Kind::Request(10), &runs);
    let ended = counted(&agents, Kind::Control, &runs);
    drop(release);

    assert_eq!(reason(failed.recv_timeout(WAIT).unwrap()), UNKNOWN);
    assert!(
        failed.recv_timeout(Duration::from_millis(100)).is_err(),
        "answered once"
    );
    assert_eq!(behind.recv_timeout(WAIT).unwrap(), Reply::Done);
    assert_eq!(ended.recv_timeout(WAIT).unwrap(), Reply::Done);

    let (tell, generation) = mpsc::channel();
    agents.post(Queued::plain(
        Kind::Internal,
        Box::new(move |book| {
            let _ = tell.send(book.generation);
        }),
    ));
    assert_eq!(generation.recv_timeout(WAIT).unwrap(), 1, "a fresh book took over");
    assert_eq!(sessions(&agents), Reply::Sessions(Vec::new()));
    assert_eq!(panicked.load(Ordering::SeqCst), 1, "the failed job is not run again");
    assert_eq!(runs.load(Ordering::SeqCst), 2, "each waiting job ran once");
}

#[test]
fn a_session_whose_agent_goes_away_mid_call_ends_the_call_without_an_answer() {
    let agents = Agents::new(Weak::new());
    let (answer, heard) = reply();
    let (keep, kept) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
    agents.answered(Kind::Request(0), answer, move |_, answer: Pending| {
        let _ = keep.send(Box::new(move || answer.send(Reply::Done)));
    });
    let callback = kept.recv_timeout(WAIT).unwrap();
    assert!(heard.recv_timeout(Duration::from_millis(100)).is_err());
    drop(callback);
    assert_eq!(reason(heard.recv_timeout(WAIT).unwrap()), UNKNOWN);
}

#[test]
fn a_thread_that_ended_refuses_what_waited_and_the_next_call_starts_one() {
    let agents = Agents::new(Weak::new());
    let queue = Arc::new(Queue::default());
    let (answer, heard) = reply();
    queue
        .push(Queued::answered(Kind::Request(1), Pending::new(answer), |_, _| {}))
        .ok()
        .unwrap();
    drop(Gone(&queue));
    assert_eq!(reason(heard.recv_timeout(WAIT).unwrap()), NOT_RUN);
    *agents.worker.lock_ignoring_poison() = Some(queue);
    assert_eq!(sessions(&agents), Reply::Sessions(Vec::new()));
}

#[test]
fn under_backpressure_the_limits_hold_order_is_kept_and_ending_gets_through() {
    let agents = Agents::new(Weak::new());
    let release = hold(&agents);
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut answers = Vec::new();
    for index in 0..REQUESTS {
        let (answer, heard) = reply();
        let order = Arc::clone(&order);
        agents.answered(Kind::Request(1), answer, move |_, answer: Pending| {
            order.lock_ignoring_poison().push(index);
            answer.send(Reply::Done);
        });
        answers.push(heard);
    }
    let (answer, refused) = reply();
    agents.list(answer);
    assert_eq!(
        reason(refused.recv_timeout(WAIT).unwrap()),
        BUSY,
        "refused at once, not dropped"
    );
    let (answer, ended) = reply();
    agents.end(ide_wire::SERVER_SESSIONS + 7, answer);
    drop(release);

    for heard in answers {
        assert_eq!(heard.recv_timeout(WAIT).unwrap(), Reply::Done);
    }
    assert_eq!(ended.recv_timeout(WAIT).unwrap(), Reply::Done);
    assert_eq!(*order.lock_ignoring_poison(), (0..REQUESTS).collect::<Vec<_>>());
}

/// What starting a missing agent under `id` in the agents' current book gives.
fn start_at(agents: &Agents, id: u64) -> Result<(), ide_session::LaunchError> {
    let (tell, started) = mpsc::channel();
    agents.post(Queued::plain(
        Kind::Internal,
        Box::new(move |book| {
            let launch = ide_session::Launch::new(
                ide_session::AgentPath::claude(std::path::PathBuf::from("/nowhere/claude")),
                std::path::Path::new("/"),
                Vec::new(),
                ide_session::UserChoices::default(),
            );
            let _ = tell.send(
                book.registry
                    .start_at(SessionId::new(id), launch, Box::new(ide_session::UserRule)),
            );
        }),
    ));
    started.recv_timeout(WAIT).unwrap()
}

fn not_free(started: &Result<(), ide_session::LaunchError>) -> bool {
    matches!(started, Err(ide_session::LaunchError::Start(why)) if why.contains("not free"))
}

#[test]
fn a_fresh_book_numbers_after_every_session_given_before() {
    let agents = Agents::new(Weak::new());
    agents.numbered.store(ide_wire::SERVER_SESSIONS + 41, Ordering::Relaxed);
    let given = start_at(&agents, ide_wire::SERVER_SESSIONS + 41);
    assert!(!not_free(&given), "an id given before counts as this book's: {given:?}");
    let next = start_at(&agents, ide_wire::SERVER_SESSIONS + 42);
    assert!(not_free(&next), "the next id is still to be given: {next:?}");
}
