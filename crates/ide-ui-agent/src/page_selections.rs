//! The answers awaited from pages about what is selected on them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// What runs once a page said what is selected on it.
type Waiting = Box<dyn FnOnce(Option<String>)>;

/// The answers awaited from pages about what is selected on them, by id.
pub(crate) struct PageSelections {
    waiting: RefCell<HashMap<u64, Waiting>>,
    next: Cell<u64>,
}

impl Default for PageSelections {
    fn default() -> Self {
        PageSelections {
            waiting: RefCell::new(HashMap::new()),
            next: Cell::new(1),
        }
    }
}

impl PageSelections {
    /// Keeps `done` until its page answers; the key to `settle` it with.
    pub(crate) fn wait(&self, done: impl FnOnce(Option<String>) + 'static) -> u64 {
        let key = self.next.get();
        self.next.set(key + 1);
        self.waiting.borrow_mut().insert(key, Box::new(done));
        key
    }

    /// Hands `selection` to what waits for the answer `key`, once.
    pub(crate) fn settle(&self, key: u64, selection: Option<String>) {
        let done = self.waiting.borrow_mut().remove(&key);
        if let Some(done) = done {
            done(selection);
        }
    }
}
