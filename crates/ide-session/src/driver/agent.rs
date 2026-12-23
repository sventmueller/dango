//! The agent's session that runs behind the driver, with what it reports and the thread as the driver last saw it:
//! the three change together when another session takes over.

use std::sync::Arc;

use ide_thread::Thread;

use crate::backend::Backend;
use crate::inbox::{Inbox, Pending};

pub(super) struct Agent {
    backend: Backend,
    /// What the session reports to; the next one gets another, so nothing late from the one before counts.
    reports: Arc<Inbox>,
    seen: Arc<Thread>,
}

impl Agent {
    /// The session `backend`, which reports to `reports`.
    pub(super) fn new(backend: Backend, reports: Arc<Inbox>) -> Agent {
        let seen = backend.snapshot();
        Agent { backend, reports, seen }
    }

    /// The thread as of the last [`Agent::look`].
    pub(super) fn seen(&self) -> &Arc<Thread> {
        &self.seen
    }

    /// Takes in the thread as it is now.
    pub(super) fn look(&mut self) {
        self.seen = self.backend.snapshot();
    }

    pub(super) fn reports(&self) -> &Arc<Inbox> {
        &self.reports
    }

    pub(super) fn take_reports(&self) -> Pending {
        self.reports.take()
    }
}

impl std::ops::Deref for Agent {
    type Target = Backend;

    fn deref(&self) -> &Backend {
        &self.backend
    }
}
