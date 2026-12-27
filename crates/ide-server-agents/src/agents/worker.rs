//! The registry's thread (E311): it runs the queue's jobs one after another. A job that panics ends the session it
//! works on and no other (E450); where even that fails, every session of the book ends before a fresh book takes the
//! jobs that wait. No request runs twice and none stays unanswered.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use ide_core::LockIgnoringPoison;
use ide_process::Supervisor;
use ide_session::{Registry, SessionId};
use ide_thread::actor::{Actor, SERVER};
use ide_wire::refusal::NOT_RUN;

use super::queue::{Poster, Queue};
use super::sessions::Sessions;
use super::{Book, Finishes, Host, SharedNotifier, flush, watch};

/// How the registry's thread starts; a test hands in one that fails.
pub(super) type Spawner = fn(Box<dyn FnOnce() + Send>) -> std::io::Result<()>;

/// What every book of the registry's thread shares.
#[derive(Clone)]
pub(super) struct Setup {
    pub(super) host: Weak<dyn Host>,
    pub(super) notifier: SharedNotifier,
    pub(super) finishes: Finishes,
    pub(super) git: &'static super::git::LoginGit,
    /// The highest session number given, which a later book numbers after so no client meets an id again.
    pub(super) numbered: Arc<AtomicU64>,
    pub(super) kept: Arc<Mutex<super::kept_prompts::Kept>>,
    pub(super) listed: super::Listed,
}

/// What a failed book leaves its successor: the released sessions, which hold no process.
#[derive(Default)]
struct Carried {
    sessions: Sessions,
}

pub(super) fn thread(body: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("server-agents".into())
        .spawn(body)
        .map(drop)
}

/// A queue with the registry's thread `spawner` started on it.
pub(super) fn start(setup: Setup, spawner: Spawner) -> std::io::Result<Arc<Queue>> {
    let queue = Arc::new(Queue::default());
    let theirs = Arc::clone(&queue);
    spawner(Box::new(move || run(&theirs, &setup)))?;
    Ok(queue)
}

/// Refuses what waits once the thread ends, however it ends.
struct Gone<'a>(&'a Queue);

impl Drop for Gone<'_> {
    fn drop(&mut self) {
        for job in self.0.close() {
            job.refuse(NOT_RUN);
        }
    }
}

fn run(queue: &Arc<Queue>, setup: &Setup) {
    let _gone = Gone(queue);
    let mut carried = Carried::default();
    for generation in 0.. {
        let mut book = book(queue, setup, generation, carried);
        if !serve(queue, &mut book) {
            return;
        }
        carried = match catch_unwind(AssertUnwindSafe(move || salvage(book))) {
            Ok(carried) => carried,
            Err(_) => {
                ide_core::diag::report("server", "the agents' sessions could not be ended in order");
                Carried::default()
            }
        };
    }
}

fn book(queue: &Arc<Queue>, setup: &Setup, generation: u64, carried: Carried) -> Book {
    let poster = Poster::of(queue);
    let pending: Arc<Mutex<HashSet<SessionId>>> = Arc::default();
    let woken = poster.clone();
    let wake = move |session: SessionId| {
        if !pending.lock_ignoring_poison().insert(session) {
            return;
        }
        let pending = Arc::clone(&pending);
        let job = move |book: &mut Book| {
            pending.lock_ignoring_poison().remove(&session);
            flush(book, session);
        };
        woken.send_of(session, Box::new(job));
    };
    let earlier = setup.host.upgrade().map_or(0, |host| host.tabs().kept().sessions);
    let numbered = (setup.numbered.load(Ordering::Relaxed))
        .max(earlier)
        .max(ide_wire::SERVER_SESSIONS);
    poster.send(watch::parking(generation));
    Book {
        registry: Registry::new(Supervisor::global().clone(), Arc::new(wake)).numbered_after(numbered),
        sessions: carried.sessions,
        host: Weak::clone(&setup.host),
        jobs: poster,
        notifier: Arc::clone(&setup.notifier),
        finishes: Arc::clone(&setup.finishes),
        git: setup.git,
        generation,
        numbered: Arc::clone(&setup.numbered),
        kept: Arc::clone(&setup.kept),
        listed: Arc::clone(&setup.listed),
        hearers: super::asking::Hearers::new(),
    }
}

fn after_job(book: &mut Book) {
    super::asking::let_go(book);
    super::calls::tell_changes(book);
}

/// Runs jobs until the queue closes, false then, or until the book is past use, true then.
pub(super) fn serve(queue: &Queue, book: &mut Book) -> bool {
    while let Some(job) = queue.pop() {
        let session = job.session();
        let ran = catch_unwind(AssertUnwindSafe(|| {
            job.run(book);
            after_job(book);
        }));
        if ran.is_ok() {
            continue;
        }
        let contained = || {
            contain(book, session);
            after_job(book);
        };
        if catch_unwind(AssertUnwindSafe(contained)).is_err() {
            ide_core::diag::report(
                "server",
                "a job of the agents failed and left no order; their sessions end and start afresh",
            );
            return true;
        }
    }
    false
}

/// Ends the session `failed` a job panicked over, and any session a failed start left half made; the others run on.
fn contain(book: &mut Book, failed: Option<SessionId>) {
    let what = failed.map_or_else(
        || "a job of the agents failed; their sessions run on".to_owned(),
        |session| format!("a job of session {} failed; it ends, the others run on", session.get()),
    );
    ide_core::diag::report("server", what);
    let half_made = (book.registry.ids().into_iter()).filter(|session| !book.sessions.contains(*session));
    let ending: HashSet<SessionId> = half_made.chain(failed).collect();
    for session in ending {
        let_go(book, session);
        book.sessions.recover(session);
        if let Some(host) = book.host.upgrade() {
            host.connected()
                .broadcast(&ide_wire::Event::SessionFed { id: session.get() });
        }
    }
}

/// Ends the running `session`; one nobody follows whose agent can resume it is released, so a client turning to it
/// later starts it again without repeating what it did.
fn let_go(book: &mut Book, session: SessionId) {
    let resumable =
        (book.registry.get(session)).is_some_and(|driver| !driver.is_ended() && driver.session_id().is_some());
    let alone = (book.sessions.get(session)).is_some_and(|record| record.clients().is_empty());
    if resumable && alone {
        watch::park(book, session);
    } else {
        if let Some(host) = book.host.upgrade() {
            host.tabs().session_ended(session.get(), &Actor::of(SERVER));
        }
        super::prompt_handover::released(book, session);
        book.registry.remove(session);
    }
}

/// Ends every running session of a failed book.
fn salvage(mut book: Book) -> Carried {
    for session in book.registry.ids() {
        let_go(&mut book, session);
    }
    Carried {
        sessions: std::mem::take(&mut book.sessions).left_by_a_failed_book(),
    }
}

#[cfg(test)]
mod tests;
