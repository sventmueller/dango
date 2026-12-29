//! A file of which only the latest state counts, written on a thread of its own or right away: what a caller hands in
//! later takes the place of what still waits, and an older state never lands over a newer one.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use ide_core::LockRepairing;

type Write = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    waiting: Option<Write>,
    writing: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    rests: Condvar,
}

/// The writer of one file; callers hand in the states in the order they came about.
#[derive(Default)]
pub struct Latest(Arc<Shared>);

/// Lets the next write begin, also after a panic.
struct Turn<'a>(&'a Shared);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.lock().writing = false;
        self.0.rests.notify_all();
    }
}

impl Latest {
    /// Runs `write` soon, unless a later state comes before its turn.
    pub fn soon(&self, write: impl FnOnce() + Send + 'static) {
        // A thread is on its way for what waits already.
        let is_first = self.0.lock().waiting.replace(Box::new(write)).is_none();
        if is_first {
            let shared = Arc::clone(&self.0);
            ide_core::thread::detach_or_run("server-keeps", move || shared.write_waiting());
        }
    }

    /// Runs `write` right away in place of what waits, once a write under way is through.
    pub fn now<T>(&self, write: impl FnOnce() -> T) -> T {
        let mut state = self.0.resting();
        state.waiting = None;
        state.writing = true;
        drop(state);
        let _turn = Turn(&self.0);
        write()
    }

    /// Returns once nothing waits any more.
    pub fn flush(&self) {
        self.0.write_waiting();
        drop(self.0.resting());
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock_repairing("a file to be kept", |_| {})
    }

    /// The state once no write is under way.
    fn resting(&self) -> MutexGuard<'_, State> {
        let mut state = self.lock();
        while state.writing {
            state = match self.rests.wait(state) {
                Ok(state) => state,
                Err(poisoned) => {
                    drop(poisoned.into_inner());
                    self.lock()
                }
            };
        }
        state
    }

    fn write_waiting(&self) {
        loop {
            let mut state = self.resting();
            let Some(write) = state.waiting.take() else { return };
            state.writing = true;
            drop(state);
            let _turn = Turn(self);
            write();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn a_later_state_takes_the_place_of_one_that_waits_and_never_lands_before_it() {
        let latest = Latest::default();
        let written: Arc<Mutex<Vec<u8>>> = Arc::default();
        let note = |n: u8| {
            let written = Arc::clone(&written);
            move || written.lock().unwrap().push(n)
        };
        let (begun, begins) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let first = note(1);
        latest.soon(move || {
            begun.send(()).unwrap();
            let _ = gate.recv();
            first();
        });
        begins.recv().unwrap();
        latest.soon(note(2));
        latest.soon(note(3));
        drop(release);
        latest.flush();
        assert_eq!(*written.lock().unwrap(), [1, 3]);
        latest.soon(note(4));
        latest.now(note(5));
        latest.flush();
        let written = written.lock().unwrap();
        assert_eq!(written.last(), Some(&5), "{written:?}");
    }

    #[test]
    fn a_write_that_panics_does_not_hold_up_the_next() {
        let latest = Latest::default();
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| latest.now(|| panic!("no disk"))));
        assert!(failed.is_err());
        assert_eq!(latest.now(|| 7), 7);
    }
}
