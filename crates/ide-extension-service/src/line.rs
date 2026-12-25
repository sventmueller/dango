//! The service's end of the socket: calls come in, answers and an extension's questions go out.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ide_extension_wire::{Done, Failure, Frame, HostAnswer, HostCall, ToApp, WireError};

pub(crate) fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The way to the app, shared by all threads.
pub(crate) struct Line {
    out: Mutex<Box<dyn Write + Send>>,
    /// Who waits for the answer to which question; none once the app has gone.
    waiting: Mutex<Option<HashMap<u64, Sender<Answered>>>>,
    next: AtomicU64,
}

type Answered = (HostAnswer, Vec<u8>);

impl Line {
    pub(crate) fn new(out: impl Write + Send + 'static) -> Arc<Line> {
        Arc::new(Line {
            out: Mutex::new(Box::new(out)),
            waiting: Mutex::new(Some(HashMap::new())),
            next: AtomicU64::new(1),
        })
    }

    fn send(&self, frame: &Frame<ToApp>) -> Result<(), WireError> {
        frame.write(&mut *lock(&self.out))
    }

    pub(crate) fn hello(&self) {
        // An app that has gone shows when the next message is read.
        let _gone = self.send(&Frame::new(ToApp::Hello {
            version: ide_extension_wire::VERSION,
        }));
    }

    /// Answers call `id`. An answer too long to send becomes a failure, so that nobody waits for it.
    pub(crate) fn done(&self, id: u64, outcome: Result<(Done, Vec<u8>), Failure>) {
        let (outcome, body) = match outcome {
            Ok((done, body)) => (Ok(done), body),
            Err(failure) => (Err(failure), Vec::new()),
        };
        if let Err(WireError::TooLong { .. }) = self.send(&Frame::with(ToApp::Done { id, outcome }, body)) {
            let outcome = Err(Failure::Broken("the answer is too long".into()));
            let _gone = self.send(&Frame::new(ToApp::Done { id, outcome }));
        }
    }

    /// Hands the answer to question `ask` to whoever waits for it.
    pub(crate) fn answered(&self, ask: u64, answer: Answered) {
        let waiting = lock(&self.waiting).as_mut().and_then(|all| all.remove(&ask));
        if let Some(waiting) = waiting {
            // The call it was for may have ended.
            let _ended = waiting.send(answer);
        }
    }

    /// The app has gone: every question ends without an answer.
    pub(crate) fn close(&self) {
        *lock(&self.waiting) = None;
    }

    fn ask(&self, call: u64, wanted: HostCall, body: Vec<u8>) -> Option<Answered> {
        let ask = self.next.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = channel();
        lock(&self.waiting).as_mut()?.insert(ask, answer);
        match self.send(&Frame::with(ToApp::Ask { ask, call, wanted }, body)) {
            Ok(()) => answered.recv().ok(),
            Err(error) => {
                lock(&self.waiting).as_mut()?.remove(&ask);
                matches!(error, WireError::TooLong { .. })
                    .then(|| (HostAnswer::Failed("the request is too long".into()), Vec::new()))
            }
        }
    }
}

/// What an extension asks the app through: its line, the call that runs, and how long the guest may still compute.
#[derive(Clone)]
pub(crate) struct Asker {
    line: Arc<Line>,
    call: Arc<AtomicU64>,
    ends: Arc<Mutex<Instant>>,
}

impl Asker {
    pub(crate) fn new(line: Arc<Line>) -> Asker {
        Asker {
            line,
            call: Arc::default(),
            ends: Arc::new(Mutex::new(Instant::now())),
        }
    }

    /// Call `id` begins and may compute for `time`.
    pub(crate) fn begin(&self, id: u64, time: Duration) {
        self.call.store(id, Ordering::Relaxed);
        *lock(&self.ends) = Instant::now() + time;
    }

    pub(crate) fn is_late(&self) -> bool {
        Instant::now() > *lock(&self.ends)
    }

    /// The app's answer to `wanted`; the wait does not count as computing. An error ends the guest, as the app has gone.
    pub(crate) fn ask(&self, wanted: HostCall, body: Vec<u8>) -> wasmtime::Result<Answered> {
        let asked = Instant::now();
        let answer = self.line.ask(self.call.load(Ordering::Relaxed), wanted, body);
        *lock(&self.ends) += asked.elapsed();
        answer.ok_or_else(|| wasmtime::format_err!("the app has gone"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_gets_its_own_answer_and_none_once_the_app_has_gone() {
        let line = Line::new(std::io::sink());
        let asker = Asker::new(line.clone());
        let asking = std::thread::spawn({
            let asker = asker.clone();
            move || asker.ask(HostCall::Node, Vec::new()).map(|(answer, _)| answer)
        });
        // The first question has the number 1, whenever its thread gets there.
        while !lock(&line.waiting).as_ref().unwrap().contains_key(&1) {
            std::thread::yield_now();
        }
        line.answered(9, (HostAnswer::Done, Vec::new()));
        line.answered(1, (HostAnswer::Text("node".into()), Vec::new()));
        assert_eq!(asking.join().unwrap().unwrap(), HostAnswer::Text("node".into()));
        line.close();
        assert!(asker.ask(HostCall::Node, Vec::new()).is_err());
    }
}
