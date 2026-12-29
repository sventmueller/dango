//! What a self-test keeps in place of macOS, which would start the program that reads the Mac's sources and open
//! drafts in Messages and WhatsApp.

use std::cell::{Cell, RefCell};

#[derive(Default)]
pub(crate) struct StandIn {
    /// Whether the user set the program up.
    pub(crate) is_on: Cell<bool>,
    /// What would have opened, the latest last.
    pub(crate) opened: RefCell<Vec<String>>,
}
