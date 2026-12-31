//! The central workspace as this run holds it, which [`crate::context`] keeps.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;

use dispatch2::{DispatchQueue, DispatchRetained};

use ide_central::model::draft::Editing;

use super::Hub;
use super::demo::pages::Sample;
use super::kept::Held;

#[derive(Default)]
pub(crate) struct Run {
    pub(crate) hub: RefCell<Hub>,
    /// What an earlier run kept was read, or there was nothing.
    pub(crate) opened: Cell<bool>,
    /// What stands in the file, as far as this run knows.
    pub(crate) written: RefCell<Option<Held>>,
    /// A look at the servers is under way.
    pub(crate) looking: Cell<bool>,
    /// Another look was asked for meanwhile, at all servers where it says so.
    pub(crate) again: Cell<Option<bool>>,
    /// The looks at the shown server alone since one last brought what waits there.
    pub(crate) looks: Cell<u32>,
    /// When all servers were last asked, in milliseconds since 1970.
    pub(crate) asked_all: Cell<f64>,
    /// What the user changed of drafts and the server does not have, by their ids.
    pub(crate) written_on: RefCell<HashMap<String, Editing>>,
    /// What the sample's pages show, once one was opened.
    pub(crate) sample: RefCell<Option<Sample>>,
    queue: OnceCell<DispatchRetained<DispatchQueue>>,
}

impl Run {
    /// Writes the file one time after another, off the main thread.
    pub(crate) fn queue(&self) -> &DispatchQueue {
        self.queue.get_or_init(|| DispatchQueue::new("companion-hub", None))
    }
}
