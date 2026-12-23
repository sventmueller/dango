//! The start under way: a session has been asked for and has not come yet, for as long as a build or macOS takes. The
//! user may stop it meanwhile; the session that still comes then stops at once.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use super::model::session::Origin;

/// The number of a session the panel shows while its start has not returned one yet.
pub(super) const PENDING: u64 = 0;

/// How long a start waits for the login shell's environment.
pub(super) const ENVIRONMENT_WAIT: Duration = Duration::from_secs(30);

/// The one start a window can have under way.
#[derive(Default)]
pub(crate) struct Start {
    under_way: RefCell<Option<UnderWay>>,
    /// Counts the starts, so that a check for an answer finds only the start it was made for.
    count: Cell<u64>,
}

struct UnderWay {
    name: String,
    origin: Origin,
    cancel: ide_lsp::Cancel,
    stopped: bool,
}

/// What became of a start as it ends.
#[derive(Debug, PartialEq)]
pub(crate) struct Ended {
    /// The name and kind of the session it was for.
    pub(crate) session: Option<(String, Origin)>,
    /// The user stopped it before its session came.
    pub(crate) stopped: bool,
}

impl Start {
    /// A session called `name` is being started; what cancels the build it may wait for.
    pub(crate) fn begin(&self, name: &str, origin: Origin) -> ide_lsp::Cancel {
        let cancel = ide_lsp::Cancel::new();
        *self.under_way.borrow_mut() = Some(UnderWay {
            name: name.to_string(),
            origin,
            cancel: cancel.clone(),
            stopped: false,
        });
        self.count.set(self.count.get() + 1);
        cancel
    }

    pub(crate) fn is_under_way(&self) -> bool {
        self.under_way.borrow().is_some()
    }

    /// The name and kind of the session being started, for its first events.
    pub(crate) fn session(&self) -> Option<(String, Origin)> {
        self.under_way
            .borrow()
            .as_ref()
            .map(|start| (start.name.clone(), start.origin))
    }

    /// The number of the last start.
    pub(crate) fn number(&self) -> u64 {
        self.count.get()
    }

    /// Cancels the build, and has the session that still comes stopped.
    pub(crate) fn stop(&self) {
        let cancel = self.under_way.borrow_mut().as_mut().map(|start| {
            start.stopped = true;
            start.cancel.clone()
        });
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
    }

    /// The session came, or it is known why it did not: the next one can start.
    pub(crate) fn end(&self) -> Ended {
        let start = self.under_way.borrow_mut().take();
        Ended {
            stopped: start.as_ref().is_some_and(|start| start.stopped),
            session: start.map(|start| (start.name, start.origin)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_stopped_before_its_session_came_says_so_once() {
        let start = Start::default();
        let cancel = start.begin("app", Origin::Launched);
        assert!(start.is_under_way() && !cancel.is_cancelled());
        start.stop();
        assert!(cancel.is_cancelled() && start.is_under_way());
        let session = Some(("app".to_string(), Origin::Launched));
        assert_eq!(start.end(), Ended { session, stopped: true });
        start.begin("next", Origin::Attached);
        assert!(!start.end().stopped);
    }

    #[test]
    fn a_check_made_for_an_earlier_start_finds_another_number() {
        let start = Start::default();
        start.begin("app", Origin::Launched);
        let first = start.number();
        start.end();
        assert_eq!(start.number(), first);
        start.begin("app", Origin::Launched);
        assert_ne!(start.number(), first);
    }
}
