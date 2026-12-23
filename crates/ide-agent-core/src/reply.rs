//! The answer to a request of a session: a slot that whoever hears the agent, a deadline or the session's end fills
//! once, and the [`Reply`] that waits for it or hands it to a callback. No thread waits meanwhile.

use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use ide_core::{IgnoringPoison, LockIgnoringPoison};
use serde_json::Value;

use crate::session_error::{Cause, SessionError};

/// How a request ends that its agent did not answer, in the error of its path.
pub trait Unanswered: Sized + Send + 'static {
    /// The session ended first.
    fn closed() -> Self;
    /// The deadline passed first.
    fn timed_out() -> Self;
    /// The thread that was to do the work did not start.
    fn not_started(error: std::io::Error) -> Self;
}

impl<E: Send + 'static> Unanswered for SessionError<E> {
    fn closed() -> Self {
        SessionError::Closed
    }

    fn timed_out() -> Self {
        SessionError::Timeout
    }

    fn not_started(error: std::io::Error) -> Self {
        SessionError::NotStarted(Cause::new(error))
    }
}

/// How a result of the wire turns into what the caller gets.
pub type Read<T, E> = fn(Value) -> Result<T, E>;

/// Where the callback of a reply runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callback {
    /// On the thread that brings the answer, or the timer's when that came before the callback: it must not block, as
    /// the agent's output or the app's deadlines wait for it.
    Answering,
    /// On a thread of this name, which starts with the answer, so the callback may block.
    Thread(&'static str),
}

type Outcome<E> = Result<Value, E>;
type Then<E> = Box<dyn FnOnce(Outcome<E>) + Send>;

enum Stage<E> {
    Waiting,
    Answered(Outcome<E>),
    Then(Then<E>),
    Done,
}

struct Slot<E> {
    stage: Mutex<Stage<E>>,
    answered: Condvar,
}

impl<E> Slot<E> {
    fn fill(&self, outcome: Outcome<E>) {
        let then = {
            let mut stage = self.stage.lock_ignoring_poison();
            match std::mem::replace(&mut *stage, Stage::Done) {
                Stage::Waiting => {
                    *stage = Stage::Answered(outcome);
                    self.answered.notify_all();
                    return;
                }
                Stage::Then(then) => then,
                earlier @ (Stage::Answered(_) | Stage::Done) => {
                    *stage = earlier;
                    return;
                }
            }
        };
        ide_core::lane::contained(|| then(outcome));
    }
}

/// The session's end of a request; dropped unanswered, it answers that the session ended.
pub struct Answering<E: Unanswered> {
    slot: Option<Arc<Slot<E>>>,
}

impl<E: Unanswered> Answering<E> {
    /// Answers the request with `outcome`; the first answer counts.
    pub fn answer(mut self, outcome: Outcome<E>) {
        if let Some(slot) = self.slot.take() {
            slot.fill(outcome);
        }
    }

    /// Lets the request end as timed out once `limit` passed without an answer.
    pub fn expire_after(&self, limit: Duration) {
        let slot = self.slot.as_ref().map_or_else(Weak::new, Arc::downgrade);
        ide_core::timer::after(limit, move || {
            if let Some(slot) = slot.upgrade() {
                slot.fill(Err(E::timed_out()));
            }
        });
    }
}

impl<E: Unanswered> Drop for Answering<E> {
    fn drop(&mut self) {
        if let Some(slot) = self.slot.take() {
            slot.fill(Err(E::closed()));
        }
    }
}

/// The answer to a request, once it comes; dropping it leaves the request running until it is answered or times out.
#[must_use = "a reply does nothing unless it is waited for or handed a callback"]
pub struct Reply<T, E> {
    slot: Arc<Slot<E>>,
    read: Read<T, E>,
    callback: Callback,
}

/// A request's two ends: what answers it, and the reply, which reads the answer with `read` and runs its callback as
/// `callback` says.
pub fn pair<T, E: Unanswered>(read: Read<T, E>, callback: Callback) -> (Answering<E>, Reply<T, E>) {
    let slot = Arc::new(Slot {
        stage: Mutex::new(Stage::Waiting),
        answered: Condvar::new(),
    });
    let reply = Reply {
        slot: Arc::clone(&slot),
        read,
        callback,
    };
    (Answering { slot: Some(slot) }, reply)
}

impl<T: 'static, E: Unanswered> Reply<T, E> {
    /// A reply that already failed with `error`.
    pub fn failed(error: E, read: Read<T, E>, callback: Callback) -> Reply<T, E> {
        let (answering, reply) = pair(read, callback);
        answering.answer(Err(error));
        reply
    }

    /// Waits for the answer; it comes at the latest when the request times out or the session ends.
    pub fn wait(self) -> Result<T, E> {
        let mut stage = self.slot.stage.lock_ignoring_poison();
        loop {
            match std::mem::replace(&mut *stage, Stage::Done) {
                Stage::Answered(outcome) => return outcome.and_then(self.read),
                Stage::Waiting => {
                    *stage = Stage::Waiting;
                    stage = self.slot.answered.wait(stage).ignoring_poison();
                }
                Stage::Then(_) | Stage::Done => return Err(E::closed()),
            }
        }
    }

    /// Hands the answer to `f` where the path's [`Callback`] says; a panic in it is contained.
    pub fn then(self, f: impl FnOnce(Result<T, E>) + Send + 'static) {
        let read = self.read;
        let then: Then<E> = match self.callback {
            Callback::Answering => Box::new(move |outcome| f(outcome.and_then(read))),
            Callback::Thread(name) => Box::new(move |outcome| on_thread(name, outcome, move |o| f(o.and_then(read)))),
        };
        let mut stage = self.slot.stage.lock_ignoring_poison();
        match std::mem::replace(&mut *stage, Stage::Done) {
            Stage::Waiting => *stage = Stage::Then(then),
            Stage::Answered(outcome) => {
                drop(stage);
                match self.callback {
                    Callback::Answering => ide_core::timer::after(Duration::ZERO, move || then(outcome)),
                    Callback::Thread(_) => then(outcome),
                }
            }
            Stage::Then(_) | Stage::Done => {}
        }
    }
}

/// Runs `then` with `outcome` on a thread named `name`; when none starts, it hears that here instead.
fn on_thread<E: Unanswered>(name: &str, outcome: Outcome<E>, then: impl FnOnce(Outcome<E>) + Send + 'static) {
    ide_core::thread::detach_answering(
        name,
        (then, outcome),
        |(then, outcome)| {
            ide_core::lane::contained(|| then(outcome));
        },
        |(then, _), error| then(Err(E::not_started(error))),
    );
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use serde_json::json;

    use super::*;

    type Error = SessionError<String>;

    const WAIT: Duration = Duration::from_secs(5);
    const OWN: Callback = Callback::Thread("reply-test");

    fn unit(_: Value) -> Result<(), Error> {
        Ok(())
    }

    fn number(value: Value) -> Result<u64, Error> {
        value.as_u64().ok_or_else(|| SessionError::Own("no number".into()))
    }

    #[test]
    fn a_callback_hears_the_answer_on_the_answering_thread() {
        let (answering, reply) = pair(number, Callback::Answering);
        let (tx, rx) = channel();
        reply.then(move |result| tx.send((result, std::thread::current().id())).unwrap());
        assert!(rx.try_recv().is_err());
        answering.answer(Ok(json!(7)));
        assert_eq!(rx.try_recv().unwrap(), (Ok(7), std::thread::current().id()));
    }

    #[test]
    fn an_answer_that_came_first_reaches_a_later_callback_off_the_calling_thread() {
        let (answering, reply) = pair(unit, Callback::Answering);
        answering.answer(Err(SessionError::Timeout));
        let (tx, rx) = channel();
        reply.then(move |result| tx.send((result, std::thread::current().id())).unwrap());
        let (result, thread) = rx.recv_timeout(WAIT).unwrap();
        assert_eq!(result, Err(SessionError::Timeout));
        assert_ne!(thread, std::thread::current().id());
    }

    /// What a callback that may block hears, and on which thread, when the answer comes before it or after it.
    fn heard_on_its_thread(answer_first: bool) -> (Result<u64, Error>, Option<String>) {
        let (answering, reply) = pair(number, OWN);
        let (tx, rx) = channel();
        let then = move |result| {
            let name = std::thread::current().name().map(str::to_string);
            tx.send((result, name)).unwrap();
        };
        if answer_first {
            answering.answer(Ok(json!(7)));
            reply.then(then);
        } else {
            reply.then(then);
            assert!(rx.try_recv().is_err());
            answering.answer(Ok(json!(7)));
        }
        rx.recv_timeout(WAIT).unwrap()
    }

    #[test]
    fn a_callback_that_may_block_gets_a_named_thread_with_the_answer_and_not_before() {
        for answer_first in [true, false] {
            let expected = (Ok(7), Some("reply-test".to_string()));
            assert_eq!(heard_on_its_thread(answer_first), expected);
        }
    }

    #[test]
    fn a_request_dropped_by_the_session_answers_closed_and_only_once() {
        let (answering, reply) = pair(unit, OWN);
        let waiter = std::thread::spawn(move || reply.wait());
        drop(answering);
        assert_eq!(waiter.join().unwrap(), Err(SessionError::Closed));
        let (answering, reply) = pair(unit, OWN);
        let slot = Arc::clone(answering.slot.as_ref().unwrap());
        answering.answer(Err(SessionError::Timeout));
        slot.fill(Ok(json!({})));
        assert_eq!(reply.wait(), Err(SessionError::Timeout));
        let failed = Reply::failed(SessionError::Busy, unit, OWN);
        assert_eq!(failed.wait(), Err(SessionError::Busy));
    }

    #[test]
    fn a_deadline_ends_a_request_without_an_answer() {
        let (answering, reply) = pair(unit, OWN);
        answering.expire_after(Duration::from_millis(5));
        assert_eq!(reply.wait(), Err(SessionError::Timeout));
        answering.answer(Ok(json!({})));
    }

    #[test]
    fn a_panicking_callback_is_contained() {
        let (answering, reply) = pair(unit, Callback::Answering);
        reply.then(|_| panic!("a callback that panics"));
        answering.answer(Ok(json!({})));
    }
}
