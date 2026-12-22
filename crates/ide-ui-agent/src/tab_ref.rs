//! A tab handed along to work that comes back later, even from another thread, instead of looking it up by its key
//! (E143).

use std::rc::{Rc, Weak};

use dispatch2::MainThreadBound;
use objc2::MainThreadMarker;

use crate::tab::AgentTab;

/// The tab, without keeping it open.
pub(crate) struct TabRef(MainThreadBound<Weak<AgentTab>>);

impl TabRef {
    pub(crate) fn of(tab: &AgentTab) -> TabRef {
        TabRef(MainThreadBound::new(tab.me.borrow().clone(), tab.mtm))
    }

    /// The tab while it is open; none off the main thread.
    pub(crate) fn get(&self) -> Option<Rc<AgentTab>> {
        self.0.get(MainThreadMarker::new()?).upgrade()
    }
}
