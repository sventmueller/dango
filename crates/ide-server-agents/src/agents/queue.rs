//! The queue of the registry's thread (E311, E312): clients' requests are bounded by count and by the bytes they hold,
//! stopping and ending keep room of their own, the server's own jobs are always taken, and a request leaves it either
//! run or refused with a reason that says whether it ran.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};

use ide_core::LockRepairing;
use ide_session::SessionId;
use ide_wire::{Refusal, refusal};

use super::{Answer, Book, Job};

/// How many clients' requests may wait at once.
pub(super) const REQUESTS: usize = 256;
/// How many bytes the waiting requests may hold; one larger request is still taken into an empty queue.
pub(super) const BYTES: usize = 64 << 20;
/// The places beyond [`REQUESTS`] that only stopping and ending take.
pub(super) const RESERVED: usize = 32;

/// How a job is let into the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// A client's request holding that many bytes of payload.
    Request(usize),
    /// A client's request that stops or ends something.
    Control,
    /// The server's own work, at most one per session or client at a time.
    Internal,
}

/// The answer a request owes, which says that the request ended without one when it is dropped unanswered.
pub(super) struct Pending<T> {
    answer: Option<Answer<T>>,
    begun: bool,
}

impl<T> Pending<T> {
    pub(super) fn new(answer: Answer<T>) -> Pending<T> {
        Pending {
            answer: Some(answer),
            begun: false,
        }
    }

    pub(super) fn send(self, reply: T) {
        self.settle(Ok(reply));
    }

    pub(super) fn refuse(self, why: Refusal) {
        self.settle(Err(why));
    }

    pub(super) fn settle(mut self, answered: Result<T, Refusal>) {
        if let Some(answer) = self.answer.take() {
            answer(answered);
        }
    }

    fn begin(mut self) -> Pending<T> {
        self.begun = true;
        self
    }
}

impl<T> Drop for Pending<T> {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            let code = if self.begun { refusal::UNCLEAR } else { refusal::NOT_RUN };
            answer(Err(Refusal::of(code)));
        }
    }
}

/// A job that owes an answer, whatever the answer is.
trait Owing: Send {
    fn run(self: Box<Self>, book: &mut Book);
    fn refuse(self: Box<Self>, why: Refusal);
}

struct Answered<T, F> {
    pending: Pending<T>,
    job: F,
}

impl<T, F: FnOnce(&mut Book, Pending<T>) + Send> Owing for Answered<T, F> {
    fn run(self: Box<Self>, book: &mut Book) {
        (self.job)(book, self.pending.begin());
    }

    fn refuse(self: Box<Self>, why: Refusal) {
        self.pending.refuse(why);
    }
}

enum Run {
    Plain(Job),
    Answered(Box<dyn Owing>),
}

pub(super) struct Queued {
    run: Run,
    kind: Kind,
    /// The session the job works on, which alone ends should the job fail.
    session: Option<SessionId>,
}

impl Queued {
    /// The job as one that works on `session` alone.
    pub(super) fn of(self, session: SessionId) -> Queued {
        Queued {
            session: Some(session),
            ..self
        }
    }

    pub(super) fn session(&self) -> Option<SessionId> {
        self.session
    }

    /// A job without an answer, whose callbacks a caller waiting on them sees dropped when it does not run.
    pub(super) fn plain(kind: Kind, job: Job) -> Queued {
        Queued {
            run: Run::Plain(job),
            kind,
            session: None,
        }
    }

    /// A job that owes `pending` its answer.
    pub(super) fn answered<T: 'static>(
        kind: Kind,
        pending: Pending<T>,
        job: impl FnOnce(&mut Book, Pending<T>) + Send + 'static,
    ) -> Queued {
        Queued {
            run: Run::Answered(Box::new(Answered { pending, job })),
            kind,
            session: None,
        }
    }

    pub(super) fn run(self, book: &mut Book) {
        match self.run {
            Run::Plain(job) => job(book),
            Run::Answered(owing) => owing.run(book),
        }
    }

    pub(super) fn refuse(self, code: &str) {
        match self.run {
            Run::Plain(_) => {}
            Run::Answered(owing) => owing.refuse(Refusal::of(code)),
        }
    }
}

#[derive(Default)]
struct State {
    jobs: VecDeque<Queued>,
    requests: usize,
    held: usize,
    /// The sessions whose jobs wait until the disk has what the job before them needs there.
    paused: HashSet<SessionId>,
    closed: bool,
}

impl State {
    /// Takes out the oldest job whose session is not paused.
    fn next(&mut self) -> Option<Queued> {
        let paused = &self.paused;
        let at = (self.jobs.iter()).position(|job| job.session.is_none_or(|session| !paused.contains(&session)))?;
        self.jobs.remove(at)
    }

    /// Counts the waiting requests and their bytes again from the jobs.
    fn repair(&mut self) {
        self.requests = 0;
        self.held = 0;
        for job in &self.jobs {
            match job.kind {
                Kind::Request(bytes) => {
                    self.requests += 1;
                    self.held += bytes;
                }
                Kind::Control => self.requests += 1,
                Kind::Internal => {}
            }
        }
    }
}

/// The jobs that wait for the registry's thread, in the order they were taken.
#[derive(Default)]
pub(super) struct Queue {
    state: Mutex<State>,
    ready: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("agent job queue", State::repair)
    }

    /// Takes `job` at the end, or gives it back with the code of the refusal.
    pub(super) fn push(&self, job: Queued) -> Result<(), (Queued, &'static str)> {
        let mut state = self.lock();
        if state.closed {
            return Err((job, refusal::NOT_RUN));
        }
        let taken = match job.kind {
            Kind::Request(bytes) => {
                state.requests < REQUESTS && (state.held == 0 || state.held.saturating_add(bytes) <= BYTES)
            }
            Kind::Control => state.requests < REQUESTS + RESERVED,
            Kind::Internal => true,
        };
        if !taken {
            return Err((job, refusal::BUSY));
        }
        match job.kind {
            Kind::Request(bytes) => {
                state.requests += 1;
                state.held += bytes;
            }
            Kind::Control => state.requests += 1,
            Kind::Internal => {}
        }
        state.jobs.push_back(job);
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    /// The oldest job of no paused session, once there is one; `None` once the queue is closed.
    pub(super) fn pop(&self) -> Option<Queued> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if let Some(job) = state.next() {
                match job.kind {
                    Kind::Request(bytes) => {
                        state.requests -= 1;
                        state.held -= bytes;
                    }
                    Kind::Control => state.requests -= 1,
                    Kind::Internal => {}
                }
                return Some(job);
            }
            state = match self.ready.wait(state) {
                Ok(state) => state,
                Err(poisoned) => {
                    drop(poisoned.into_inner());
                    self.lock()
                }
            };
        }
    }

    /// Lets the jobs of `session` wait until [`Queue::go_on`], while those of the others run.
    pub(super) fn pause(&self, session: SessionId) {
        self.lock().paused.insert(session);
    }

    pub(super) fn is_paused(&self, session: SessionId) -> bool {
        self.lock().paused.contains(&session)
    }

    /// Lets the jobs of `session` run again, `job` before all others; gives it back where the queue is closed.
    pub(super) fn go_on(&self, session: SessionId, job: Queued) -> Result<(), Queued> {
        let mut state = self.lock();
        state.paused.remove(&session);
        if state.closed {
            return Err(job);
        }
        state.jobs.push_front(job);
        drop(state);
        self.ready.notify_one();
        Ok(())
    }

    /// Takes no more jobs and hands back those that wait.
    pub(super) fn close(&self) -> Vec<Queued> {
        let mut state = self.lock();
        state.closed = true;
        let left = std::mem::take(&mut state.jobs).into_iter().collect();
        state.requests = 0;
        state.held = 0;
        drop(state);
        self.ready.notify_all();
        left
    }

    pub(super) fn is_closed(&self) -> bool {
        self.lock().closed
    }

    /// The clients' requests that wait and the bytes they hold.
    #[cfg(test)]
    pub(super) fn load(&self) -> (usize, usize) {
        let state = self.lock();
        (state.requests, state.held)
    }
}

/// How the server's own work reaches the queue, which it does not keep alive.
#[derive(Clone)]
pub(super) struct Poster(Weak<Queue>);

impl Poster {
    pub(super) fn of(queue: &Arc<Queue>) -> Poster {
        Poster(Arc::downgrade(queue))
    }

    pub(super) fn send(&self, job: Job) {
        if let Some(queue) = self.0.upgrade() {
            let _ = queue.push(Queued::plain(Kind::Internal, job));
        }
    }

    /// Runs `write`, which waits for the disk, on a thread of its own and then the job `then` makes of what it gave,
    /// before any other job of `session`; the jobs of the other sessions run meanwhile.
    pub(super) fn write_first<T: Send + 'static>(
        &self,
        session: SessionId,
        write: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(T) -> Queued + Send + 'static,
    ) {
        if let Some(queue) = self.0.upgrade() {
            queue.pause(session);
        }
        let queue = Weak::clone(&self.0);
        ide_core::thread::detach_or_run("server-prompt", move || {
            let job = then(write()).of(session);
            let refused = match queue.upgrade() {
                Some(queue) => queue.go_on(session, job).err(),
                None => Some(job),
            };
            if let Some(job) = refused {
                job.refuse(refusal::NOT_RUN);
            }
        });
    }

    /// Whether a job of `session` waits for the disk.
    pub(super) fn is_paused(&self, session: SessionId) -> bool {
        self.0.upgrade().is_some_and(|queue| queue.is_paused(session))
    }

    /// [`Poster::send`] for a job that works on `session` alone.
    pub(super) fn send_of(&self, session: SessionId, job: Job) {
        if let Some(queue) = self.0.upgrade() {
            let _ = queue.push(Queued::plain(Kind::Internal, job).of(session));
        }
    }
}

#[cfg(test)]
mod tests;
