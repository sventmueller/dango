//! The focus of a terminal view and what watches its window.

pub(crate) mod model;

use std::cell::RefCell;

use ide_ui_common::util::Observation;

use self::model::Focus;

/// The focus of a terminal view and what watches its window.
#[derive(Default)]
pub(crate) struct Presence {
    pub(crate) focus: Focus,
    pub(crate) observers: RefCell<Vec<Observation>>,
}

impl Presence {
    /// Whether keys typed now reach the view: it is the first responder of the key window.
    pub(crate) fn focused(&self) -> bool {
        self.focus.focused()
    }

    /// Stops watching the window, as the view goes.
    pub(crate) fn stop(&self) {
        self.observers.borrow_mut().clear();
    }
}
