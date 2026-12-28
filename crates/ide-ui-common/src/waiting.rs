//! Those who wait until an object is in a state, such as an agent for the end of a test run; the object has them looked
//! at whenever it changed, so nobody polls.

use std::cell::{Cell, RefCell};

/// How a wait ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Ready,
    /// The time was up first.
    Late,
    /// What was waited for cannot come any more, for this reason.
    Refused(String),
}

type Ready<P> = Box<dyn Fn(&P) -> bool>;
type Done<P> = Box<dyn FnOnce(&P, End)>;

struct Waiter<P> {
    id: u64,
    ready: Ready<P>,
    done: Done<P>,
}

/// The waits for the object `P` that keeps this.
pub struct Waiting<P> {
    last: Cell<u64>,
    waiters: RefCell<Vec<Waiter<P>>>,
}

impl<P> Default for Waiting<P> {
    fn default() -> Waiting<P> {
        Waiting {
            last: Cell::new(0),
            waiters: RefCell::default(),
        }
    }
}

impl<P> Waiting<P> {
    /// Has `done` called once `ready` holds at a [`Waiting::look`]; the wait's number, for [`Waiting::end`].
    pub fn wait(&self, ready: impl Fn(&P) -> bool + 'static, done: impl FnOnce(&P, End) + 'static) -> u64 {
        let id = self.last.get() + 1;
        self.last.set(id);
        self.waiters.borrow_mut().push(Waiter {
            id,
            ready: Box::new(ready),
            done: Box::new(done),
        });
        id
    }

    /// Ends the waits for the state `of` is in now.
    pub fn look(&self, of: &P) {
        let ready: Vec<Waiter<P>> = {
            let mut waiters = self.waiters.borrow_mut();
            waiters.extract_if(.., |waiter| (waiter.ready)(of)).collect()
        };
        for waiter in ready {
            (waiter.done)(of, End::Ready);
        }
    }

    /// Ends the wait `id` as `end`, unless it ended before.
    pub fn end(&self, of: &P, id: u64, end: End) {
        let found = {
            let mut waiters = self.waiters.borrow_mut();
            let at = waiters.iter().position(|waiter| waiter.id == id);
            at.map(|at| waiters.remove(at))
        };
        if let Some(waiter) = found {
            (waiter.done)(of, end);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    type Heard = Rc<RefCell<Vec<(u32, End)>>>;

    fn wait(waiting: &Waiting<u32>, least: u32, heard: &Heard) -> u64 {
        let heard = heard.clone();
        waiting.wait(
            move |now| *now >= least,
            move |now, end| heard.borrow_mut().push((*now, end)),
        )
    }

    #[test]
    fn each_wait_ends_once_by_its_state_or_by_its_number() {
        let (waiting, heard) = (Waiting::default(), Heard::default());
        let first = wait(&waiting, 2, &heard);
        let second = wait(&waiting, 5, &heard);
        waiting.look(&1);
        assert!(heard.borrow().is_empty());
        waiting.look(&3);
        waiting.end(&3, first, End::Late);
        waiting.end(&4, second, End::Refused("gone".into()));
        waiting.look(&9);
        assert_eq!(*heard.borrow(), [(3, End::Ready), (4, End::Refused("gone".into()))]);
    }

    #[test]
    fn a_wait_that_ends_can_begin_another() {
        let waiting: Rc<Waiting<u32>> = Rc::default();
        let heard = Heard::default();
        let (again, told) = (waiting.clone(), heard.clone());
        waiting.wait(
            |_| true,
            move |_, _| {
                wait(&again, 1, &told);
            },
        );
        waiting.look(&1);
        assert!(heard.borrow().is_empty());
        waiting.look(&1);
        assert_eq!(*heard.borrow(), [(1, End::Ready)]);
    }
}
