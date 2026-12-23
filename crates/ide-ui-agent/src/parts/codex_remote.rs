//! What a tab keeps of Remote Control for its Codex session.

use std::cell::RefCell;

use ide_session::Handle;

use crate::header::Remote;

/// Remote Control of a tab's Codex session: what the tab is doing about it while Codex's shared daemon starts or moves
/// the thread there.
#[derive(Default)]
pub(crate) struct CodexRemote {
    pub(crate) turning: RefCell<Option<Turning>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Turning {
    On,
    Moving,
    Failed(String),
}

impl CodexRemote {
    pub(crate) fn shown(&self, session: &Handle) -> Remote {
        match self.turning.borrow().as_ref() {
            Some(Turning::On) => Remote::Connecting,
            Some(Turning::Moving) => Remote::Moving,
            Some(Turning::Failed(why)) => Remote::Failed(why.clone()),
            None => Remote::of(&session.remote_control()),
        }
    }

    pub(crate) fn heard(&self) {
        if matches!(self.turning.borrow().as_ref(), Some(Turning::Failed(_))) {
            self.turning.borrow_mut().take();
        }
    }
}
