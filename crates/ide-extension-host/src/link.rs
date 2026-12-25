//! One run of the service: the calls under way, and the thread that watches their time and the service's memory from
//! outside, since a grammar's own code cannot be interrupted from within (E548).

use std::collections::HashMap;
use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ide_core::{IgnoringPoison, LockIgnoringPoison, system};
use ide_extension_wire::{
    Call, Done, Failure, Frame, HostAnswer, HostCall, ToApp, ToService, VERSION, WireError, limits,
};

use crate::error::{Error, ServiceError};
use crate::starter::{Control, Started};

/// How often the running calls are looked at.
const LOOK: Duration = Duration::from_millis(50);

/// How long the service may take for its first word.
const GREETING: Duration = Duration::from_secs(10);

/// Why a run of the service is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    Crashed,
    TooSlow,
    TooMuchMemory,
    /// The app ended it, as it had no work.
    Stopped,
}

impl From<Ended> for Error {
    fn from(ended: Ended) -> Error {
        match ended {
            Ended::Crashed => ServiceError::Crashed.into(),
            Ended::TooSlow => ServiceError::TooSlow.into(),
            Ended::TooMuchMemory => ServiceError::TooMuchMemory.into(),
            Ended::Stopped => Error::Stopped,
        }
    }
}

/// The measures a run is held to; tests set tighter ones.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bounds {
    pub(crate) idle: Duration,
    pub(crate) service_memory: u64,
    pub(crate) language_memory: u64,
    /// The longest any call may take beside its own limit.
    pub(crate) longest: Duration,
    /// How long the service may take for its first word.
    pub(crate) greeting: Duration,
}

impl Default for Bounds {
    fn default() -> Bounds {
        Bounds {
            idle: limits::IDLE,
            service_memory: limits::SERVICE_MEMORY,
            language_memory: limits::LANGUAGE_MEMORY,
            longest: Duration::MAX,
            greeting: GREETING,
        }
    }
}

pub(crate) struct Link {
    pub(crate) pid: u32,
    /// Which run it is, so that what was loaded into an earlier one is known to be gone.
    pub(crate) run: u64,
    pub(crate) started: Instant,
    control: Box<dyn Control>,
    bounds: Bounds,
    out: Mutex<UnixStream>,
    /// The same socket, to close it while a thread is stuck writing.
    socket: UnixStream,
    /// When the process started, which tells it from a later one of the same number.
    born: Option<u64>,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    next: u64,
    calls: HashMap<u64, Running>,
    ended: Option<(Ended, Instant)>,
    /// Since when nothing runs.
    idle: Instant,
    /// What each grammar added to the service's memory.
    languages: HashMap<u64, i64>,
    /// The grammar at work when the run ended.
    culprit: Option<u64>,
}

struct Running {
    events: Sender<Event>,
    limit: Duration,
    /// How long it worked before it last asked the app for something.
    used: Duration,
    /// Since when it works; none while the app does.
    since: Option<Instant>,
    grammar: Option<Measured>,
}

impl Running {
    /// The app is asked; false when it already is.
    fn pause(&mut self, now: Instant) -> bool {
        let Some(since) = self.since.take() else {
            return false;
        };
        self.used += now.saturating_duration_since(since);
        true
    }

    /// Whether it worked longer than it may, the time the app or the user took left out.
    fn is_late(&self, now: Instant) -> bool {
        let latest = self
            .since
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        self.used + latest > self.limit + limits::GRACE
    }
}

/// The memory of the service around a call that works with a grammar.
#[derive(Clone, Copy)]
struct Measured {
    grammar: u64,
    before: u64,
    /// Whether no other call ran beside it, whose memory would be counted for this one.
    alone: bool,
}

enum Event {
    Done(Result<(Done, Vec<u8>), Failure>),
    Ask(u64, HostCall, Vec<u8>),
}

/// What the app answers an extension with.
pub(crate) type Answered = (HostAnswer, Vec<u8>);

impl Link {
    /// Greets the service that just started and watches it from now on.
    pub(crate) fn new(started: Started, run: u64, bounds: Bounds) -> Result<Arc<Link>, Error> {
        let born = system::start_time(started.pid);
        // Until macOS knows of work it runs the service at background priority, where a busy Mac hardly lets it start.
        started.control.work();
        let reading = match greet(&started.stream, bounds.greeting) {
            Ok(reading) => reading,
            Err(error) => {
                // One that lives on would be handed the next start's socket and refuse it.
                started.control.end();
                kill(started.pid, born);
                return Err(error);
            }
        };
        started.control.rest();
        let stream = started.stream;
        let link = Arc::new(Link {
            pid: started.pid,
            run,
            started: Instant::now(),
            control: started.control,
            bounds,
            socket: stream.try_clone().map_err(ServiceError::Start)?,
            born,
            out: Mutex::new(stream),
            state: Mutex::new(State {
                next: 1,
                calls: HashMap::new(),
                ended: None,
                idle: Instant::now(),
                languages: HashMap::new(),
                culprit: None,
            }),
            changed: Condvar::new(),
        });
        let (reader, watcher) = (link.clone(), link.clone());
        let started = ide_core::thread::detach("extension answers", move || reader.read(reading))
            .map_err(|unstarted| unstarted.error)
            .and_then(|()| {
                ide_core::thread::detach("extension limits", move || watcher.watch())
                    .map_err(|unstarted| unstarted.error)
            });
        if let Err(error) = started {
            link.end(Ended::Stopped);
            return Err(ServiceError::Start(error).into());
        }
        Ok(link)
    }

    /// Why and when it ended, if it did.
    pub(crate) fn ended(&self) -> Option<(Ended, Instant)> {
        self.state.lock_ignoring_poison().ended
    }

    /// The grammar that was at work when it ended.
    pub(crate) fn culprit(&self) -> Option<u64> {
        self.state.lock_ignoring_poison().culprit
    }

    /// Makes `call` and waits for its outcome; what the extension asks for in between, `answer` answers on this thread.
    pub(crate) fn call(
        &self,
        call: Call,
        body: Vec<u8>,
        answer: &mut dyn FnMut(HostCall, Vec<u8>) -> Answered,
    ) -> Result<(Done, Vec<u8>), Error> {
        self.make(call, None, body, answer)
    }

    /// Makes `call`, whose memory counts for `grammar`; a grammar asks for nothing.
    pub(crate) fn colour(&self, grammar: u64, call: Call, body: Vec<u8>) -> Result<(Done, Vec<u8>), Error> {
        let nothing = &mut |_, _| (HostAnswer::Failed("a grammar asks for nothing".into()), Vec::new());
        self.make(call, Some(grammar), body, nothing)
    }

    fn make(
        &self,
        call: Call,
        grammar: Option<u64>,
        body: Vec<u8>,
        answer: &mut dyn FnMut(HostCall, Vec<u8>) -> Answered,
    ) -> Result<(Done, Vec<u8>), Error> {
        let (id, events) = self.begin(&call, grammar)?;
        if let Err(error) = self.send(&Frame::with(ToService::Call { id, call }, body)) {
            self.finish(id);
            return Err(match error {
                WireError::TooLong { .. } => Error::Extension(Failure::Invalid),
                _ => self.lost(),
            });
        }
        loop {
            match events.recv() {
                Ok(Event::Done(outcome)) => return outcome.map_err(Error::Extension),
                Ok(Event::Ask(ask, wanted, body)) => {
                    let (answer, body) = answer(wanted, body);
                    self.resume(id);
                    let sent = match self.send(&Frame::with(ToService::Answer { ask, answer }, body)) {
                        Err(WireError::TooLong { .. }) => {
                            let answer = HostAnswer::Failed("the answer is too long".into());
                            self.send(&Frame::new(ToService::Answer { ask, answer }))
                        }
                        sent => sent,
                    };
                    if sent.is_err() {
                        self.finish(id);
                        return Err(self.lost());
                    }
                }
                Err(_) => return Err(self.lost()),
            }
        }
    }

    fn lost(&self) -> Error {
        self.end(Ended::Crashed);
        self.ended().map_or(Ended::Crashed, |(ended, _)| ended).into()
    }

    fn send(&self, frame: &Frame<ToService>) -> Result<(), WireError> {
        frame.write(&mut *self.out.lock_ignoring_poison())
    }

    fn begin(&self, call: &Call, grammar: Option<u64>) -> Result<(u64, Receiver<Event>), Error> {
        let (events, received) = channel();
        let mut state = self.state.lock_ignoring_poison();
        if let Some((ended, _)) = state.ended {
            return Err(ended.into());
        }
        let alone = state.calls.is_empty();
        if alone {
            self.control.work();
        } else {
            for running in state.calls.values_mut() {
                if let Some(measured) = &mut running.grammar {
                    measured.alone = false;
                }
            }
        }
        let id = state.next;
        state.next += 1;
        let grammar = grammar.and_then(|grammar| {
            Some(Measured {
                grammar,
                before: system::physical_footprint(self.pid)?,
                alone,
            })
        });
        if let Call::UnloadGrammar { grammar } = call {
            state.languages.remove(grammar);
        }
        state.calls.insert(
            id,
            Running {
                events,
                limit: limit_of(call).min(self.bounds.longest),
                used: Duration::ZERO,
                since: Some(Instant::now()),
                grammar,
            },
        );
        self.changed.notify_all();
        Ok((id, received))
    }

    /// The app has answered, so the service works again.
    fn resume(&self, id: u64) {
        if let Some(running) = self.state.lock_ignoring_poison().calls.get_mut(&id) {
            running.since = Some(Instant::now());
        }
    }

    /// Call `id` is over.
    fn finish(&self, id: u64) -> Option<Sender<Event>> {
        let mut state = self.state.lock_ignoring_poison();
        let running = state.calls.remove(&id)?;
        if let Some(measured) = running.grammar.filter(|measured| measured.alone) {
            let now = system::physical_footprint(self.pid).unwrap_or(measured.before);
            let taken = state.languages.entry(measured.grammar).or_default();
            *taken = (*taken + grown(measured.before, now)).max(0);
            if too_much(*taken, self.bounds.language_memory) {
                state.culprit = Some(measured.grammar);
                drop(state);
                self.end(Ended::TooMuchMemory);
                return Some(running.events);
            }
        }
        if state.calls.is_empty() {
            state.idle = Instant::now();
            self.control.rest();
        }
        self.changed.notify_all();
        Some(running.events)
    }

    fn read(&self, mut from: UnixStream) {
        // An unreadable message ends the run like the end of the service does.
        while let Ok(Some(frame)) = Frame::<ToApp>::read(&mut from) {
            match frame.head {
                ToApp::Hello { .. } => break,
                ToApp::Done { id, outcome } => {
                    let events = self.finish(id);
                    if let Some(events) = events {
                        // Whoever waited may have stopped waiting.
                        let _gone = events.send(Event::Done(outcome.map(|done| (done, frame.body))));
                    }
                }
                ToApp::Ask { ask, call, wanted } => {
                    let mut state = self.state.lock_ignoring_poison();
                    let Some(running) = state.calls.get_mut(&call) else {
                        break;
                    };
                    // One question at a time; a second one before the answer to the first breaks the protocol.
                    if !running.pause(Instant::now()) {
                        break;
                    }
                    let _gone = running.events.send(Event::Ask(ask, wanted, frame.body));
                }
            }
        }
        self.end(Ended::Crashed);
    }

    /// Ends the run; the first reason counts.
    pub(crate) fn end(&self, why: Ended) {
        let mut state = self.state.lock_ignoring_poison();
        if state.ended.is_some() {
            return;
        }
        state.ended = Some((why, Instant::now()));
        let at_work = state.calls.values().find_map(|running| running.grammar);
        state.culprit = state.culprit.or(at_work.map(|measured| measured.grammar));
        state.calls.clear();
        drop(state);
        self.changed.notify_all();
        // macOS would start one that crashed again to give it the message.
        if why != Ended::Crashed {
            self.control.end();
        }
        // The service may have closed it first.
        let _closed = self.socket.shutdown(Shutdown::Both);
        kill(self.pid, self.born);
    }

    fn watch(&self) {
        let mut state = self.state.lock_ignoring_poison();
        while state.ended.is_none() {
            if state.calls.is_empty() {
                let left = self.bounds.idle.saturating_sub(state.idle.elapsed());
                if left.is_zero() {
                    drop(state);
                    return self.end(Ended::Stopped);
                }
                state = self.changed.wait_timeout(state, left).ignoring_poison().0;
                continue;
            }
            state = self.changed.wait_timeout(state, LOOK).ignoring_poison().0;
            if let Some(why) = self.excess(&state) {
                drop(state);
                return self.end(why);
            }
        }
    }

    /// What the service takes too much of, if anything.
    fn excess(&self, state: &State) -> Option<Ended> {
        let now = Instant::now();
        if state.calls.values().any(|running| running.is_late(now)) {
            return Some(Ended::TooSlow);
        }
        let now = system::physical_footprint(self.pid)?;
        let language = |running: &Running| {
            running
                .grammar
                .filter(|measured| measured.alone)
                .is_some_and(|measured| {
                    let before = state.languages.get(&measured.grammar).copied().unwrap_or(0);
                    too_much(before + grown(measured.before, now), self.bounds.language_memory)
                })
        };
        (now > self.bounds.service_memory || state.calls.values().any(language)).then_some(Ended::TooMuchMemory)
    }
}

/// Exchanges the first words over `stream`; gives the end to read from.
fn greet(mut stream: &UnixStream, patience: Duration) -> Result<UnixStream, Error> {
    let broken = |error: WireError| ServiceError::Start(io::Error::other(error.to_string()));
    let mut reading = stream.try_clone().map_err(ServiceError::Start)?;
    reading.set_read_timeout(Some(patience)).map_err(ServiceError::Start)?;
    Frame::new(ToService::Hello { version: VERSION })
        .write(&mut stream)
        .map_err(broken)?;
    let Some(hello) = Frame::<ToApp>::read(&mut reading).map_err(broken)? else {
        return Err(ServiceError::Start(io::Error::other("it ended at once")).into());
    };
    if hello.head != (ToApp::Hello { version: VERSION }) {
        let why = "it is of another version than the app";
        return Err(ServiceError::Start(io::Error::other(why)).into());
    }
    reading.set_read_timeout(None).map_err(ServiceError::Start)?;
    Ok(reading)
}

/// Ends the process `pid` unless the number is another's by now, which was not `born` then.
fn kill(pid: u32, born: Option<u64>) {
    if born.is_some()
        && system::start_time(pid) == born
        && let Ok(pid) = libc::pid_t::try_from(pid)
    {
        let _gone = system::send_signal(pid, libc::SIGKILL);
    }
}

fn grown(before: u64, now: u64) -> i64 {
    i64::try_from(now).unwrap_or(i64::MAX) - i64::try_from(before).unwrap_or(i64::MAX)
}

fn too_much(taken: i64, limit: u64) -> bool {
    u64::try_from(taken).is_ok_and(|taken| taken > limit)
}

/// How long the service may work on `call`.
fn limit_of(call: &Call) -> Duration {
    match call {
        Call::Prepare | Call::PrepareGrammar { .. } => limits::COMPILE,
        // Code that was not prepared is compiled first.
        Call::Load { .. } => limits::COMPILE + limits::GUEST,
        Call::Run { .. } => limits::GUEST,
        Call::LoadGrammar { .. } => limits::LOAD,
        Call::Unload { .. }
        | Call::UnloadGrammar { .. }
        | Call::Open { .. }
        | Call::Edit { .. }
        | Call::Colour { .. }
        | Call::Close { .. } => limits::PARSE,
    }
}

#[cfg(test)]
mod tests;
