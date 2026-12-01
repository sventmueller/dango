//! The graphics protocols' reads and decodes (E27) away from the screen's lock: the terminal hands each out and keeps
//! the output after it, a lane does it, and the reader thread brings back what it came to, or gives it up after the
//! loader's deadline. A read or decode that stalled that long trips a breaker: the next ones of its kind fail at once
//! for `COOL_DOWN`, so a decoder that stopped answering or a network volume that hangs holds up one image, not every
//! one, and cannot tie up the lane's threads one after the other.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use polling::Poller;
use term_base::LockIgnoringPoison;
use term_base::lane::Lane;
use term_vt::Terminal;
use term_vt::graphics::{LoadRequest, Loaded, Loader, Medium, Pixels};

/// How long reads or decodes fail at once after one of them stalled.
const COOL_DOWN: Duration = Duration::from_secs(30);

/// Each session waits for one load at a time, so this many waiting jobs stand for that many sessions' images.
static LANE: Lane = Lane::with_start("terminal-loads", 2, 32, term_base::priority::user_initiated);

static READS: Breaker = Breaker::new();
static DECODES: Breaker = Breaker::new();

/// Refuses its kind of work until a while after it last stalled.
struct Breaker(Mutex<Option<Instant>>);

impl Breaker {
    const fn new() -> Breaker {
        Breaker(Mutex::new(None))
    }

    fn open(&self) -> bool {
        self.0
            .lock_ignoring_poison()
            .is_some_and(|until| Instant::now() < until)
    }

    fn trip(&self) {
        *self.0.lock_ignoring_poison() = Some(Instant::now() + COOL_DOWN);
    }
}

/// What a load is doing, so a stall is laid at the right door.
const WORKING: u8 = 0;
const READING: u8 = 1;
const DECODING: u8 = 2;

/// The owner's loader, watched for what it is doing and kept from the kind of work that stalled lately.
struct Watched {
    inner: Arc<dyn Loader>,
    stage: Arc<AtomicU8>,
}

impl Loader for Watched {
    fn read(&self, medium: Medium, name: &str, offset: u64, size: u64) -> Option<Vec<u8>> {
        if READS.open() {
            return None;
        }
        self.stage.store(READING, Ordering::Release);
        let read = self.inner.read(medium, name, offset, size);
        self.stage.store(WORKING, Ordering::Release);
        read
    }

    fn decode(&self, bytes: &[u8]) -> Option<Pixels> {
        if DECODES.open() {
            return None;
        }
        self.stage.store(DECODING, Ordering::Release);
        let decoded = self.inner.decode(bytes);
        self.stage.store(WORKING, Ordering::Release);
        decoded
    }

    fn covers(&self, c: char) -> Option<bool> {
        self.inner.covers(c)
    }

    fn deadline(&self) -> Duration {
        self.inner.deadline()
    }
}

/// What came back from the lane: the result, or the number of a load that panicked.
enum Answer {
    Done(Loaded),
    Lost(u64),
}

struct Waiting {
    id: u64,
    until: Instant,
    stage: Arc<AtomicU8>,
}

/// The load a session's output waits for.
pub(crate) struct Loads {
    waiting: Option<Waiting>,
    /// An answer `wait` took off the channel.
    early: Option<Answer>,
    answers: Receiver<Answer>,
    sender: Sender<Answer>,
    poller: Arc<Poller>,
}

impl Loads {
    /// Loads whose answers wake `poller`.
    pub(crate) fn new(poller: Arc<Poller>) -> Loads {
        let (sender, answers) = channel();
        Loads {
            waiting: None,
            early: None,
            answers,
            sender,
            poller,
        }
    }

    /// Whether the output waits for a load.
    pub(crate) fn waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// When the load waited for is given up.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.waiting.as_ref().map(|waiting| waiting.until)
    }

    /// Starts the loads `terminal` handed out; one the lane cannot take fails at once.
    pub(crate) fn start(&mut self, terminal: &mut Terminal) {
        loop {
            let requests = terminal.take_loads();
            if requests.is_empty() {
                return;
            }
            let loader = terminal.graphics_loader();
            for request in requests {
                if let Err(id) = self.run(request, loader.clone()) {
                    terminal.abandon_load(id, false);
                }
            }
        }
    }

    fn run(&mut self, request: LoadRequest, loader: Option<Arc<dyn Loader>>) -> Result<(), u64> {
        let id = request.id();
        let Some(inner) = loader else { return Err(id) };
        let deadline = inner.deadline();
        let stage = Arc::new(AtomicU8::new(WORKING));
        let watched = Watched {
            inner,
            stage: Arc::clone(&stage),
        };
        let (sender, poller) = (self.sender.clone(), Arc::clone(&self.poller));
        let job = move || {
            let answer =
                term_base::lane::contained(|| request.perform(&watched)).map_or(Answer::Lost(id), Answer::Done);
            let _ = sender.send(answer);
            let _ = poller.notify();
        };
        if let Err(refused) = LANE.try_run(job) {
            term_base::diag::report("loading an image a program sent", format!("{refused:?}"));
            return Err(id);
        }
        self.waiting = Some(Waiting {
            id,
            until: Instant::now() + deadline,
            stage,
        });
        Ok(())
    }

    /// Waits without the screen's lock until the load waited for is answered or its deadline passes.
    pub(crate) fn wait(&mut self) {
        let Some(until) = self.deadline() else { return };
        if self.early.is_some() {
            return;
        }
        match self
            .answers
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            Ok(answer) => self.early = Some(answer),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
        }
    }

    /// Hands `terminal` what came back for the load it waits for, or gives that load up past its deadline, and starts
    /// what parsing the output held after it handed out; whether the terminal went on.
    pub(crate) fn settle(&mut self, terminal: &mut Terminal) -> bool {
        let mut moved = false;
        while let Some((id, until)) = self.waiting.as_ref().map(|waiting| (waiting.id, waiting.until)) {
            let answer = self.early.take().or_else(|| self.answers.try_recv().ok());
            match answer {
                Some(Answer::Done(loaded)) if loaded.id() == id => {
                    self.waiting = None;
                    terminal.finish_load(loaded);
                }
                Some(Answer::Lost(lost)) if lost == id => {
                    let stage = self.give_up();
                    terminal.abandon_load(id, stage == DECODING);
                }
                // An answer to a load given up before.
                Some(_) => continue,
                None if Instant::now() >= until => {
                    let stage = self.give_up();
                    match stage {
                        READING => READS.trip(),
                        DECODING => DECODES.trip(),
                        _ => {}
                    }
                    term_base::diag::report("an image a program sent", "reading or decoding it stalled");
                    terminal.abandon_load(id, stage == DECODING);
                }
                None => break,
            }
            moved = true;
            self.start(terminal);
        }
        moved
    }

    /// Stops waiting; what the load was doing then.
    fn give_up(&mut self) -> u8 {
        self.waiting
            .take()
            .map_or(WORKING, |waiting| waiting.stage.load(Ordering::Acquire))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tripped_breaker_refuses_until_its_cool_down_passed() {
        let breaker = Breaker::new();
        assert!(!breaker.open());
        breaker.trip();
        assert!(breaker.open());
        *breaker.0.lock_ignoring_poison() = Some(Instant::now());
        assert!(!breaker.open());
    }
}
