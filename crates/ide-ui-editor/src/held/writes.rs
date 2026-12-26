//! The writes of one editor's document: which one runs, by its number, who hears of it, and the saves that wait for it,
//! so that every caller hears exactly once and an answer for a write that is no longer the running one changes
//! nothing.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Names one write of an editor's document among all its writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SaveId(pub(crate) u64);

/// How a save came about, which decides on what it does beside writing and how the user hears that it failed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Manner {
    /// Somebody asked for it, and a failure is told in a dialog.
    #[default]
    Asked,
    /// The user left the editor (E562); it does what ⌘S does, without a dialog.
    Leaving,
    /// Typing rested for a moment (E562); it writes the text as it is, without a dialog.
    Pause,
}

impl Manner {
    /// Whether the editor saved on its own, which never opens a dialog.
    pub(crate) fn is_automatic(self) -> bool {
        self != Manner::Asked
    }
}

/// Settles whether a write its lane holds is made: the first to claim it decides, the lane as it begins the write or the
/// editor that takes it back.
#[derive(Debug, Clone, Default)]
pub(crate) struct Claim(Arc<AtomicBool>);

impl Claim {
    /// Whether the caller is the first.
    pub(crate) fn take(&self) -> bool {
        !self.0.swap(true, Ordering::AcqRel)
    }
}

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
    /// How the running write came about, or the last one.
    pub(crate) manner: Manner,
    /// Of the running write or the last one.
    pub(crate) claim: Claim,
    /// What hears of the running write once it is over.
    pub(crate) after: Vec<C>,
    /// The saves that start once no write runs.
    pub(crate) waiting: Vec<Waiting<C>>,
    /// The next write waits for `let_go`, as while the document's file moves.
    pub(crate) held: bool,
}

impl<C> Default for Writes<C> {
    fn default() -> Self {
        Writes {
            writing: Writing::Idle,
            issued: 0,
            manner: Manner::default(),
            claim: Claim::default(),
            after: Vec::new(),
            waiting: Vec::new(),
            held: false,
        }
    }
}

impl<C> Writes<C> {
    #[cfg(test)]
    pub(crate) fn writing(&self) -> Writing {
        self.writing
    }

    /// Whether a save has to wait: for the write that runs or until the writes are let go.
    pub(crate) fn is_writing(&self) -> bool {
        self.writing != Writing::Idle || self.held
    }

    /// Has the next write wait for `let_go`; false, and nothing held, while a write runs or something else holds them.
    #[cfg(any(test, feature = "lsp"))]
    pub(crate) fn hold(&mut self) -> bool {
        !self.is_writing() && !std::mem::replace(&mut self.held, true)
    }

    /// The writes no longer wait; whether they did.
    pub(crate) fn let_go(&mut self) -> bool {
        std::mem::take(&mut self.held)
    }

    /// Whether the write `id` is the one that runs.
    pub(crate) fn is_running(&self, id: SaveId) -> bool {
        self.writing.id() == Some(id)
    }

    /// Starts a write that came about in this `manner`, which runs until `finish` hears of it.
    pub(crate) fn start(&mut self, manner: Manner) -> SaveId {
        self.issued += 1;
        self.manner = manner;
        self.claim = Claim::default();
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

    /// Whether the running write is one the editor began on its own and that nobody asked for since.
    pub(crate) fn is_unasked(&self) -> bool {
        matches!(self.writing, Writing::Running(_)) && self.manner.is_automatic() && self.waiting.is_empty()
    }

    /// Takes back a running write nobody asked for, unless its lane has begun it; whether it did.
    pub(crate) fn withdraw(&mut self) -> bool {
        let withdrawn = self.is_unasked() && self.claim.take();
        if withdrawn {
            self.writing = Writing::Idle;
        }
        withdrawn
    }

    /// The editor closes: no write runs for it anymore, one nobody asked for is not made unless its lane has begun it,
    /// and every caller still waiting hears of that.
    pub(crate) fn close(&mut self) -> Vec<C> {
        self.withdraw();
        self.writing = Writing::Idle;
        self.held = false;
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
        let id = writes.start(Manner::Asked);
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
        let first = writes.start(Manner::Asked);
        writes.listen(caller(&heard, "save"));
        assert_eq!(writes.finish(first), Some(false));
        let second = writes.start(Manner::Asked);
        assert!(writes.release().0.is_empty(), "nobody hears while the overwrite runs");
        assert_eq!(writes.finish(first), None);
        assert!(writes.is_running(second));
        let (_, waiting) = end(&mut writes, second, Outcome::Written);
        assert!(waiting.is_empty());
        assert_eq!(*heard.borrow(), [("save", Outcome::Written)]);
    }

    /// A write the editor began on its own is not made once it was taken back, as before the question whether to save, or
    /// once the editor closed.
    #[test]
    fn a_write_nobody_asked_for_is_taken_back_until_its_lane_begins_it() {
        for manner in [Manner::Pause, Manner::Leaving] {
            for close in [false, true] {
                let mut writes = Writes::<Then>::default();
                let id = writes.start(manner);
                let lane = writes.claim.clone();
                if close {
                    assert!(writes.close().is_empty());
                } else {
                    assert!(writes.withdraw());
                }
                assert!(!lane.take(), "{manner:?}: the lane leaves it out");
                assert!(!writes.is_writing() && writes.finish(id).is_none());
                writes.start(manner);
                assert!(writes.claim.take(), "the next one is made");
            }
        }
    }

    #[test]
    fn a_held_document_keeps_its_saves_until_it_is_let_go() {
        let heard: Heard = Rc::default();
        let mut writes = Writes::<Then>::default();
        let id = writes.start(Manner::Asked);
        assert!(!writes.hold(), "the write that runs ends first");
        assert_eq!(writes.finish(id), Some(false));
        assert!(writes.hold() && !writes.hold());
        assert!(writes.is_writing() && !writes.again() && !writes.is_unasked());
        writes.wait(Waiting {
            target: None,
            then: caller(&heard, "meanwhile"),
        });
        assert!(writes.release().1.is_empty(), "nothing begins while held");
        assert!(writes.let_go() && !writes.let_go());
        assert_eq!(writes.release().1.len(), 1);
        assert!(!writes.is_writing());
        assert!(writes.hold());
        writes.close();
        assert!(!writes.is_writing());
    }

    #[test]
    fn a_write_its_lane_has_begun_is_waited_for() {
        let mut writes = Writes::<Then>::default();
        let id = writes.start(Manner::Pause);
        assert!(writes.claim.take());
        assert!(!writes.withdraw());
        assert!(writes.is_unasked() && writes.is_running(id));
        assert_eq!(writes.finish(id), Some(false));
        assert!(!writes.is_unasked());
    }

    #[test]
    fn a_write_somebody_asked_for_is_made_whatever_becomes_of_the_editor() {
        let asked = |prepare: fn(&mut Writes<Then>)| {
            let mut writes = Writes::<Then>::default();
            prepare(&mut writes);
            let lane = writes.claim.clone();
            assert!(!writes.is_unasked() && !writes.withdraw());
            writes.close();
            assert!(lane.take());
        };
        asked(|writes| {
            writes.start(Manner::Asked);
        });
        asked(|writes| {
            writes.start(Manner::Pause);
            writes.again();
        });
        asked(|writes| {
            writes.start(Manner::Leaving);
            writes.wait(Waiting {
                target: None,
                then: Box::new(|_| {}),
            });
        });
    }

    /// An editor that closes while it writes lets every caller hear once, the running one and the waiting ones alike.
    #[test]
    fn closing_answers_every_caller() {
        let heard: Heard = Rc::default();
        let mut writes = Writes::<Then>::default();
        let id = writes.start(Manner::Asked);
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
