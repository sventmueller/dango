//! The turns whole threads take on one connection (E471): a thread of tens of megabytes asked for beside others fills
//! the server's queue for the connection, so one is under way at a time, those of sessions on screen first.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use ide_core::LockRepairing;

/// Whether a session is on screen now, shared by all that ask for its thread.
pub type Front = Arc<AtomicBool>;

#[derive(Default)]
struct Line {
    taken: bool,
    next: u64,
    waiting: Vec<(u64, Front)>,
    /// Those that will ask for a turn once the calls before it are through.
    expected: Vec<(u64, Front)>,
}

impl Line {
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Who takes the next turn; nobody while one is taken, or while a session on screen is about to ask.
    fn first(&self) -> Option<u64> {
        if self.taken {
            return None;
        }
        let in_front = |entry: &&(u64, Front)| entry.1.load(Ordering::Relaxed);
        match self.waiting.iter().find(in_front) {
            Some((number, _)) => Some(*number),
            None if self.expected.iter().any(|entry| in_front(&entry)) => None,
            None => self.waiting.first().map(|(number, _)| *number),
        }
    }
}

#[derive(Default)]
struct Shared {
    line: Mutex<Line>,
    moved: Condvar,
}

impl Shared {
    /// The line, which every change leaves whole.
    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock_repairing("the turns of whole threads", |_| {})
    }

    fn change(&self, change: impl FnOnce(&mut Line)) {
        change(&mut self.line());
        self.moved.notify_all();
    }
}

/// The turns of one connection.
#[derive(Clone, Default)]
pub struct Turns(Arc<Shared>);

/// A turn, which the next follows once it is dropped.
#[must_use = "the turn ends with its guard"]
pub struct Turn(Arc<Shared>);

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.change(|line| line.taken = false);
    }
}

/// Says that a session will ask for a turn, so that one on screen is not overtaken by others that ask sooner.
#[must_use = "nothing is expected once the guard is dropped"]
pub struct Expected(Arc<Shared>, u64);

impl Drop for Expected {
    fn drop(&mut self) {
        self.0
            .change(|line| line.expected.retain(|(number, _)| *number != self.1));
    }
}

impl Turns {
    /// Waits for a turn for the session that is on screen while `front` says so.
    pub fn take(&self, front: &Front) -> Turn {
        let mut line = self.0.line();
        let number = line.number();
        line.waiting.push((number, Arc::clone(front)));
        while line.first() != Some(number) {
            line = self.0.moved.wait(line).unwrap_or_else(PoisonError::into_inner);
        }
        line.waiting.retain(|(waiting, _)| *waiting != number);
        line.taken = true;
        Turn(Arc::clone(&self.0))
    }

    /// Announces that the session of `front` will take a turn while the answer is held.
    pub fn expect(&self, front: &Front) -> Expected {
        let mut line = self.0.line();
        let number = line.number();
        line.expected.push((number, Arc::clone(front)));
        Expected(Arc::clone(&self.0), number)
    }

    /// How many wait for a turn now.
    pub fn waiting(&self) -> usize {
        self.0.line().waiting.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(shown: bool) -> Front {
        Arc::new(AtomicBool::new(shown))
    }

    /// A line in which `sessions`, each on screen or not, wait in this order.
    fn line(sessions: &[bool]) -> Line {
        let mut line = Line::default();
        for shown in sessions {
            let number = line.number();
            line.waiting.push((number, front(*shown)));
        }
        line
    }

    #[test]
    fn a_session_on_screen_goes_before_those_that_asked_sooner() {
        assert_eq!(line(&[false, false]).first(), Some(1));
        assert_eq!(line(&[false, true, true]).first(), Some(2));
        let mut line = line(&[false, true]);
        line.taken = true;
        assert_eq!(line.first(), None, "one at a time");
    }

    #[test]
    fn one_on_screen_that_is_about_to_ask_is_waited_for_until_it_asked_or_left_the_screen() {
        let mut line = line(&[false]);
        let shown = front(true);
        line.expected.push((9, Arc::clone(&shown)));
        assert_eq!(line.first(), None);
        shown.store(false, Ordering::Relaxed);
        assert_eq!(line.first(), Some(1));
        shown.store(true, Ordering::Relaxed);
        line.waiting.push((10, shown));
        assert_eq!(line.first(), Some(10), "its own expectation does not hold it up");
    }

    #[test]
    fn turns_come_one_after_another_whoever_waits_on_another_thread() {
        let turns = Turns::default();
        let running = Arc::new(AtomicBool::new(false));
        let first = turns.take(&front(false));
        let others: Vec<_> = (0..4)
            .map(|n| {
                let (turns, running) = (turns.clone(), Arc::clone(&running));
                std::thread::spawn(move || {
                    let expected = turns.expect(&front(n == 3));
                    let turn = turns.take(&front(n == 3));
                    assert!(!running.swap(true, Ordering::SeqCst), "two at once");
                    running.store(false, Ordering::SeqCst);
                    drop((turn, expected));
                })
            })
            .collect();
        drop(first);
        for other in others {
            other.join().unwrap();
        }
        assert_eq!(turns.waiting(), 0);
    }
}
