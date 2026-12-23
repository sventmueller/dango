//! The writes of one editor's document: which one runs, by its number, who hears of it, and the saves that wait for it,
//! so that every caller hears exactly once and an answer for a write that is no longer the running one changes
//! nothing.

use std::path::PathBuf;

/// Names one write of an editor's document among all its writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SaveId(pub(crate) u64);

/// Whether a write of the editor's document runs, on its lane or waiting for room there, and whether ⌘S asked for
/// another meanwhile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Writing {
    #[default]
    Idle,
    Running(SaveId),
    /// Running, and the document saves again once it is written.
    Again(SaveId),
}

impl Writing {
    pub(crate) fn id(self) -> Option<SaveId> {
        match self {
            Writing::Idle => None,
            Writing::Running(id) | Writing::Again(id) => Some(id),
        }
    }
}

/// A save that waits for the running write, to the document's own file for `None`, so that the writes keep their
/// order.
pub(crate) struct Waiting<C> {
    pub(crate) target: Option<PathBuf>,
    pub(crate) then: C,
}

/// The writes of one document, with `C` what hears of a write once it is over.
pub(crate) struct Writes<C> {
    pub(crate) writing: Writing,
    pub(crate) issued: u64,
    /// What hears of the running write once it is over.
    pub(crate) after: Vec<C>,
    /// The saves that start once no write runs.
    pub(crate) waiting: Vec<Waiting<C>>,
}

impl<C> Default for Writes<C> {
    fn default() -> Self {
        Writes {
            writing: Writing::Idle,
            issued: 0,
            after: Vec::new(),
            waiting: Vec::new(),
        }
    }
}

impl<C> Writes<C> {
    #[cfg(test)]
    pub(crate) fn writing(&self) -> Writing {
        self.writing
    }

    pub(crate) fn is_writing(&self) -> bool {
        self.writing != Writing::Idle
    }

    /// Whether the write `id` is the one that runs.
    pub(crate) fn is_running(&self, id: SaveId) -> bool {
        self.writing.id() == Some(id)
    }

    /// Starts a write, which runs until `finish` hears of it.
    pub(crate) fn start(&mut self) -> SaveId {
        self.issued += 1;
        let id = SaveId(self.issued);
        self.writing = Writing::Running(id);
        id
    }

    /// Has the document save again once the running write is over; whether one runs.
    pub(crate) fn again(&mut self) -> bool {
        match self.writing.id() {
            Some(id) => {
                self.writing = Writing::Again(id);
                true
            }
            None => false,
        }
    }

    /// `then` hears of the running write once it is over.
    pub(crate) fn listen(&mut self, then: C) {
        self.after.push(then);
    }

    /// The save `waiting` starts once no write runs.
    pub(crate) fn wait(&mut self, waiting: Waiting<C>) {
        self.waiting.push(waiting);
    }

    /// The write `id` is over; `None` if another write runs instead, else whether ⌘S asked for another meanwhile.
    pub(crate) fn finish(&mut self, id: SaveId) -> Option<bool> {
        if !self.is_running(id) {
            return None;
        }
        let again = matches!(self.writing, Writing::Again(_));
        self.writing = Writing::Idle;
        Some(again)
    }

    /// What hears that the writes are over and the saves that waited for them; nothing while a write runs, such as
    /// one that overwrites a change made outside after the user agreed.
    pub(crate) fn release(&mut self) -> (Vec<C>, Vec<Waiting<C>>) {
        if self.is_writing() {
            return (Vec::new(), Vec::new());
        }
        (std::mem::take(&mut self.after), std::mem::take(&mut self.waiting))
    }

    /// The editor closes: no write runs for it anymore, and every caller still waiting hears of that.
    pub(crate) fn close(&mut self) -> Vec<C> {
        self.writing = Writing::Idle;
        let mut all = std::mem::take(&mut self.after);
        all.extend(
            std::mem::take(&mut self.waiting)
                .into_iter()
                .map(|waiting| waiting.then),
        );
        all
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::super::outcome::{Failure, Outcome, Refusals};
    use super::*;
    use ide_core::lane::Refused;
    use std::time::Instant;

    type Heard = Rc<RefCell<Vec<(&'static str, Outcome)>>>;
    type Then = Box<dyn FnOnce(Outcome)>;

    fn caller(heard: &Heard, name: &'static str) -> Then {
        let heard = Rc::clone(heard);
        Box::new(move |outcome| heard.borrow_mut().push((name, outcome)))
    }

    /// Ends the running write `id` as the editor does: every caller hears `outcome` once, and the waiting saves of the
    /// document's own file share a refusal of the lane instead of starting a write of their own.
    fn end(writes: &mut Writes<Then>, id: SaveId, outcome: Outcome) -> (Option<bool>, Vec<Waiting<Then>>) {
        let again = writes.finish(id);
        let (after, waiting) = writes.release();
        for then in after {
            then(outcome);
        }
        (again, waiting)
    }

    /// A write the lane refuses keeps the document writing while it is asked again, so that later saves wait behind
    /// it; once the save gives up, the writing ends, ⌘S meanwhile does not start another, and every caller hears of
    /// the failure exactly once (E310).
    #[test]
    fn a_write_the_lane_keeps_refusing_ends_once_for_every_caller() {
        let heard: Heard = Rc::default();
        let mut writes = Writes::<Then>::default();
        let id = writes.start();
        writes.listen(caller(&heard, "close"));
        let start = Instant::now();
        let refusals = Refusals::first(start, Refused::Stopped);
        assert!(refusals.next(start).is_ok());
        assert!(writes.again(), "⌘S during the refusals waits");
        writes.wait(Waiting {
            target: None,
            then: caller(&heard, "quit"),
        });
        assert_eq!(writes.writing(), Writing::Again(id));

        let failure = refusals.next(start + std::time::Duration::from_secs(60)).unwrap_err();
        assert_eq!(failure, Failure::Unavailable);
        let (again, waiting) = end(&mut writes, id, Outcome::Failed(failure));
        assert_eq!(
            again,
            Some(true),
            "the caller learns ⌘S asked again and does not honour it after a failure"
        );
        assert!(!writes.is_writing(), "no lasting Writing::Running");
        for waiting in waiting {
            (waiting.then)(Outcome::Failed(failure));
        }
        assert_eq!(
            *heard.borrow(),
            [
                ("close", Outcome::Failed(Failure::Unavailable)),
                ("quit", Outcome::Failed(Failure::Unavailable)),
            ]
        );
        assert_eq!(writes.finish(id), None, "a late answer for it changes nothing");
        assert!(writes.release().0.is_empty());
        assert_eq!(heard.borrow().len(), 2);
    }

    /// A write that starts while ending the last one, as the overwrite the user agreed to, keeps the callers until it
    /// is over; the answer of the older write then counts as stale.
    #[test]
    fn a_follow_up_write_keeps_the_callers() {
        let heard: Heard = Rc::default();
        let mut writes = Writes::<Then>::default();
        let first = writes.start();
        writes.listen(caller(&heard, "save"));
        assert_eq!(writes.finish(first), Some(false));
        let second = writes.start();
        assert!(writes.release().0.is_empty(), "nobody hears while the overwrite runs");
        assert_eq!(writes.finish(first), None);
        assert!(writes.is_running(second));
        let (_, waiting) = end(&mut writes, second, Outcome::Written);
        assert!(waiting.is_empty());
        assert_eq!(*heard.borrow(), [("save", Outcome::Written)]);
    }

    /// An editor that closes while it writes lets every caller hear once, the running one and the waiting ones alike.
    #[test]
    fn closing_answers_every_caller() {
        let heard: Heard = Rc::default();
        let mut writes = Writes::<Then>::default();
        let id = writes.start();
        writes.listen(caller(&heard, "first"));
        writes.wait(Waiting {
            target: Some(PathBuf::from("/elsewhere")),
            then: caller(&heard, "save as"),
        });
        for then in writes.close() {
            then(Outcome::Failed(Failure::Aborted));
        }
        assert_eq!(heard.borrow().len(), 2);
        assert_eq!(writes.finish(id), None);
        assert!(writes.close().is_empty());
    }
}
