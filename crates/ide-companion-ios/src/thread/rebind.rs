//! The thread screen follows its thread when the snapshot lists it under another session id (E404), and shows how the
//! server tab behind it stands (docs/phase-30.md, E442).

use std::collections::HashSet;
use std::time::Instant;

use ide_companion::{Session, Source};
use objc2::{DefinedClass, MainThreadOnly};

use super::ThreadController;
use super::composer::Composer;
use super::history::History;
use crate::thread_model::listing::Change;

impl ThreadController {
    /// Takes in the snapshots as `source` has them now: notes the thread's session while it is listed, and moves to the
    /// session that takes its place once it is not.
    pub(crate) fn snapshot_changed(&self, source: &dyn Source) {
        if self.ivars().demo {
            return;
        }
        let session = self.session();
        let waits = self.ivars().history.get().is_some_and(History::waits);
        let change = (self.ivars().listing.borrow_mut()).changed(&session, source, waits, Instant::now());
        match change {
            Change::Nothing => {}
            Change::Redraw => self.redraw(),
            Change::Closed => {
                eprintln!("companion: the tab of thread {session} was closed");
                self.redraw();
            }
            Change::Follow(next) => self.rebind(&next),
        }
    }

    /// The thread's session as its workspace lists it, with the ids of the workspace's sessions, in a workspace that
    /// `runs` new work or not.
    pub(crate) fn listed(&self, listed: &Session, ids: HashSet<String>, runs: bool) {
        let changed = (self.ivars().listing.borrow_mut()).listed(listed, ids, runs, Instant::now());
        if changed {
            self.redraw();
        }
    }

    /// The iPhone's command that opens the thread was not answered yet: until it is, or its patience ran out, the
    /// thread starts rather than stands stopped.
    pub(crate) fn starting(&self) {
        let changed = self.ivars().listing.borrow_mut().starting(Instant::now());
        if changed {
            self.redraw();
        }
    }

    /// Shows the thread of session `next` from now on, which is this thread under the id its server gives it now.
    fn rebind(&self, next: &str) {
        eprintln!("companion: the thread {} is now {next}", self.session());
        let old = self.ivars().session.replace(next.to_owned());
        let mtm = self.mtm();
        // The prompts that wait for the old id go to the new one, and their rows stay (C10).
        crate::prompts::rebind(mtm, &old, next);
        crate::voice::rebind_dictation(mtm, &old, next);
        Composer::restore(self);
        if self.ivars().reader.has_appeared() && self.viewIfLoaded().is_some_and(|v| v.window().is_some()) {
            crate::presence::shown(mtm, &old, false);
            crate::presence::shown(mtm, next, true);
        }
        let changes = crate::changes::item(self, next, false);
        self.navigationItem().setRightBarButtonItem(Some(&changes));
        self.ivars().reader.rebound();
        self.load();
    }
}
