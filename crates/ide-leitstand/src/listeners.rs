//! Who hears of a change of a folder's orders.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// A listener's id, to stop listening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListenerId(u64);

/// What a view calls after each change of a folder's orders.
type Listener = Rc<dyn Fn(&Path)>;

/// The listeners in the order they came.
#[derive(Default)]
pub(super) struct Listeners(RefCell<Vec<(ListenerId, Listener)>>);

impl Listeners {
    pub(super) fn add(&self, listener: impl Fn(&Path) + 'static) -> ListenerId {
        let mut listeners = self.0.borrow_mut();
        let id = ListenerId(listeners.last().map_or(1, |(id, _)| id.0 + 1));
        listeners.push((id, Rc::new(listener)));
        id
    }

    /// Tells every listener that `root` changed; one of them may add another, which hears of the next change.
    pub(super) fn tell(&self, root: &Path) {
        let listeners: Vec<Listener> = self.0.borrow().iter().map(|(_, f)| f.clone()).collect();
        for listener in listeners {
            listener(root);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_listener_may_add_another_which_hears_of_the_next_change() {
        let listeners = Rc::new(Listeners::default());
        let heard = Rc::new(Cell::new(0));
        let (inner, count) = (listeners.clone(), heard.clone());
        let first = listeners.add(move |_| {
            let count = count.clone();
            inner.add(move |_| count.set(count.get() + 1));
        });
        listeners.tell(Path::new("/a"));
        assert_eq!(heard.get(), 0);
        listeners.tell(Path::new("/a"));
        assert_eq!(heard.get(), 1);
        assert_ne!(first, listeners.add(|_| {}));
    }
}
