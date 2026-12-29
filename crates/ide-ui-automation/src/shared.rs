//! What the panels and tabs of every window share: the drafts nobody saved yet, and the word that one of them changed
//! something on a server.

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::draft::Draft;

/// Reads its server's list again; false once it is gone.
type Follower = Box<dyn Fn() -> bool>;

#[derive(Default)]
pub(crate) struct Shared {
    /// What the user changed in a tab and did not save yet, by the automation's id, for as long as the app runs.
    drafts: RefCell<BTreeMap<String, Draft>>,
    followers: RefCell<Vec<Follower>>,
}

impl Shared {
    pub(crate) fn draft(&self, id: &str) -> Option<Draft> {
        self.drafts.borrow().get(id).cloned()
    }

    /// Keeps `draft` as what the user has not saved yet of the automation `id`; none forgets it.
    pub(crate) fn keep(&self, id: &str, draft: Option<Draft>) {
        let mut drafts = self.drafts.borrow_mut();
        match draft {
            Some(draft) => drafts.insert(id.to_owned(), draft),
            None => drafts.remove(id),
        };
    }

    /// Has `follower` hear of every change from now on.
    pub(crate) fn follow(&self, follower: impl Fn() -> bool + 'static) {
        self.followers.borrow_mut().push(Box::new(follower));
    }

    /// Has every panel and tab read its server's list again, after one of them changed it.
    pub(crate) fn changed(&self) {
        // Taken out while they run, as reading may open or close one of them.
        let mut followers = self.followers.take();
        followers.retain(|follower| follower());
        self.followers.borrow_mut().append(&mut followers);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn a_change_reaches_everyone_who_is_still_there() {
        let shared = Shared::default();
        let heard = Rc::new(Cell::new(0));
        for stays in [true, false] {
            let heard = heard.clone();
            shared.follow(move || {
                heard.set(heard.get() + 1);
                stays
            });
        }
        shared.changed();
        shared.changed();
        assert_eq!(heard.get(), 3);
    }
}
