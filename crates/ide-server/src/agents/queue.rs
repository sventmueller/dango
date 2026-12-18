//! The queue of the registry's thread (E311, E312): clients' requests are bounded by count and by the bytes they hold,
//! stopping and ending keep room of their own, the server's own jobs are always taken, and a request leaves it either
//! run or refused with a reason that says whether it ran.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};

use ide_core::LockRepairing;
use ide_wire::Reply;

use ide_session::SessionId;

use super::{Answer, Book, Job, refused};

/// How many clients' requests may wait at once.
pub(super) const REQUESTS: usize = 256;
/// How many bytes the waiting requests may hold; one larger request is still taken into an empty queue.
pub(super) const BYTES: usize = 64 << 20;
/// The places beyond [`REQUESTS`] that only stopping and ending take.
pub(super) const RESERVED: usize = 32;

/// Why a request did not run although it reached the server.
pub(super) const BUSY: &str = "the server's agents are busy; the request did not run";
/// Why a request that waited did not run.
pub(super) const NOT_RUN: &str = "the server's agents stopped before the request ran; it did not run";
/// Why a request that ran has no answer.
pub(crate) const UNKNOWN: &str =
    "the server's agents stopped while the request ran; whether it took effect is unknown, so it is not run again";
/// Why a request found no thread to run on.
pub(super) const NO_WORKER: &str = "the server's agents could not start; the request did not run";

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
pub(super) struct Pending {
    answer: Option<Answer>,
    begun: bool,
}

impl Pending {
    pub(super) fn new(answer: Answer) -> Pending {
        Pending {
            answer: Some(answer),
            begun: false,
        }
    }

    pub(super) fn send(mut self, reply: Reply) {
        if let Some(answer) = self.answer.take() {
            answer(reply);
        }
    }

    pub(super) fn refuse(self, reason: &str) {
        self.send(refused(reason));
    }

    fn begin(mut self) -> Pending {
        self.begun = true;
        self
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            answer(refused(if self.begun { UNKNOWN } else { NOT_RUN }));
        }
    }
}

type AnsweredJob = Box<dyn FnOnce(&mut Book, Pending) + Send>;

enum Run {
    Plain(Job),
    Answered(Pending, AnsweredJob),
}

/// A job as it waits in the queue.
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
    pub(super) fn answered(
        kind: Kind,
        pending: Pending,
        job: impl FnOnce(&mut Book, Pending) + Send + 'static,
    ) -> Queued {
        Queued {
            run: Run::Answered(pending, Box::new(job)),
            kind,
            session: None,
        }
    }

    pub(super) fn run(self, book: &mut Book) {
        match self.run {
            Run::Plain(job) => job(book),
            Run::Answered(pending, job) => job(book, pending.begin()),
        }
    }

    pub(super) fn refuse(self, reason: &str) {
        match self.run {
            Run::Plain(_) => {}
            Run::Answered(pending, _) => pending.refuse(reason),
        }
    }
}

#[derive(Default)]
struct State {
    jobs: VecDeque<Queued>,
    /// The clients' requests that wait.
    requests: usize,
    held: usize,
    closed: bool,
}

impl State {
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

    /// Takes `job` at the end, or gives it back with the reason it was not taken.
    pub(super) fn push(&self, job: Queued) -> Result<(), (Queued, &'static str)> {
        let mut state = self.lock();
        if state.closed {
            return Err((job, NOT_RUN));
        }
        let taken = match job.kind {
            Kind::Request(bytes) => {
                state.requests < REQUESTS && (state.held == 0 || state.held.saturating_add(bytes) <= BYTES)
            }
            Kind::Control => state.requests < REQUESTS + RESERVED,
            Kind::Internal => true,
        };
        if !taken {
            return Err((job, BUSY));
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

    /// The oldest job, once there is one; `None` once the queue is closed.
    pub(super) fn pop(&self) -> Option<Queued> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if let Some(job) = state.jobs.pop_front() {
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

    /// [`Poster::send`] for a job that works on `session` alone.
    pub(super) fn send_of(&self, session: SessionId, job: Job) {
        if let Some(queue) = self.0.upgrade() {
            let _ = queue.push(Queued::plain(Kind::Internal, job).of(session));
        }
    }
}

#[cfg(test)]
mod tests;
