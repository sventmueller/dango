//! The main thread as the harness plays it: what a worker hands back to the main thread in the app (`on_main`) comes
//! to the test's thread over a channel and runs there, in the order it came, when the harness pumps.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};

use super::WAIT;

type Value = Box<dyn Any + Send>;
type Then = Box<dyn FnOnce(Value)>;

/// The answers on their way to the test's thread.
pub(super) struct Pump {
    tell: Sender<(u64, Option<Value>)>,
    heard: Receiver<(u64, Option<Value>)>,
    waiting: RefCell<HashMap<u64, Then>>,
    next: Cell<u64>,
}

/// Hands a value to the test's thread once; dropped unused, it says so, so nobody waits for it.
struct Hop {
    id: u64,
    tell: Option<Sender<(u64, Option<Value>)>>,
}

impl Hop {
    fn send(mut self, value: Value) {
        if let Some(tell) = self.tell.take() {
            let _ = tell.send((self.id, Some(value)));
        }
    }
}

impl Drop for Hop {
    fn drop(&mut self) {
        if let Some(tell) = self.tell.take() {
            let _ = tell.send((self.id, None));
        }
    }
}

impl Default for Pump {
    fn default() -> Pump {
        let (tell, heard) = mpsc::channel();
        Pump {
            tell,
            heard,
            waiting: RefCell::default(),
            next: Cell::new(0),
        }
    }
}

impl Pump {
    /// `then` on the test's thread, for a worker to call with what it found, as `on_main` in the app.
    pub(super) fn hop<T: Send + 'static>(&self, then: impl FnOnce(T) + 'static) -> Box<dyn FnOnce(T) + Send> {
        let id = self.next.get();
        self.next.set(id + 1);
        let then: Then = Box::new(move |value| {
            if let Ok(value) = value.downcast::<T>() {
                then(*value);
            }
        });
        self.waiting.borrow_mut().insert(id, then);
        let hop = Hop {
            id,
            tell: Some(self.tell.clone()),
        };
        Box::new(move |value: T| hop.send(Box::new(value)))
    }

    /// Whether an answer is still on its way.
    pub(super) fn busy(&self) -> bool {
        !self.waiting.borrow().is_empty()
    }

    /// Runs what came back until nothing is on its way any more, the answers these start included.
    pub(super) fn drain(&self) {
        while self.busy() {
            let (id, value) = self
                .heard
                .recv_timeout(WAIT)
                .expect("a worker hands its answer back in time");
            let then = self.waiting.borrow_mut().remove(&id);
            if let (Some(then), Some(value)) = (then, value) {
                then(value);
            }
        }
    }
}
