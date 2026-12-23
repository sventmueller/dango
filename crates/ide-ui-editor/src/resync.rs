//! Putting an editor back in step after a bug in one of its AppKit callbacks panicked (Review B9). The panic is caught
//! so that it does not unwind through AppKit, but it may have stopped half way through following an edit: the
//! document changed, and the language servers, the colours or the unsaved marker did not.

use std::cell::Cell;

use ide_core::lane::contained;

/// A step of putting an editor back in step, with `F` what follows its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step<F> {
    /// The view shows the document's text again.
    ShowDocument,
    /// This follower takes the text from the start.
    Restart(F),
}

/// Whether an editor waits to be put back in step, and whether that runs now.
#[derive(Debug, Default)]
pub(crate) struct Recovery {
    due: Cell<bool>,
    running: Cell<bool>,
}

impl Recovery {
    /// Runs `f`, a callback from AppKit, or gives `fallback` when it panics, and then has `ask` request a resync on a
    /// later turn of the run loop.
    pub(crate) fn guarded<R>(&self, fallback: R, f: impl FnOnce() -> R, ask: impl FnOnce()) -> R {
        match contained(f) {
            Some(result) => result,
            None => {
                self.ask(ask);
                fallback
            }
        }
    }

    /// Has `ask` request a resync, once for any number of requests until it runs; a request while it runs is left out,
    /// so a step that always panics does not run again and again.
    pub(crate) fn ask(&self, ask: impl FnOnce()) {
        if !self.running.get() && !self.due.replace(true) {
            ask();
        }
    }

    /// Puts the editor back in step if a request is due: `run` shows the document if the view shows another text, as
    /// `drifted` tells, and restarts each of `followers`, a step that panics keeping none of the others from running.
    /// The steps that panicked.
    pub(crate) fn resync<F: Copy>(
        &self,
        drifted: impl FnOnce() -> bool,
        followers: impl IntoIterator<Item = F>,
        run: impl Fn(Step<F>),
    ) -> Vec<Step<F>> {
        if !self.due.replace(false) {
            return Vec::new();
        }
        self.running.set(true);
        let drifted = contained(drifted).unwrap_or(true);
        let failed = drifted
            .then_some(Step::ShowDocument)
            .into_iter()
            .chain(followers.into_iter().map(Step::Restart))
            .filter(|step| contained(|| run(*step)).is_none())
            .collect();
        self.running.set(false);
        failed
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const FOLLOWERS: [&str; 3] = ["servers", "colours", "layout"];
    const ALWAYS: [Step<&str>; 3] = [
        Step::Restart("servers"),
        Step::Restart("colours"),
        Step::Restart("layout"),
    ];

    #[test]
    fn a_callback_that_returns_asks_for_nothing() {
        let recovery = Recovery::default();
        let asked = Cell::new(0);
        assert_eq!(recovery.guarded(0, || 7, || asked.set(asked.get() + 1)), 7);
        assert_eq!(asked.get(), 0);
        let ran = RefCell::new(vec![]);
        assert!(
            recovery
                .resync(|| true, FOLLOWERS, |step| ran.borrow_mut().push(step))
                .is_empty()
        );
        assert!(ran.borrow().is_empty(), "nothing is due");
    }

    #[test]
    fn panics_give_the_fallback_and_ask_once_until_the_resync_runs() {
        let recovery = Recovery::default();
        let asked = Cell::new(0);
        let ask = || asked.set(asked.get() + 1);
        assert!(recovery.guarded(true, || panic!("in a callback"), ask));
        assert_eq!(recovery.guarded(3, || -> i32 { panic!("again") }, ask), 3);
        recovery.ask(ask);
        assert_eq!(asked.get(), 1);
        recovery.resync(|| false, FOLLOWERS, |_| ());
        assert!(recovery.guarded(true, || panic!("after the resync"), ask));
        assert_eq!(asked.get(), 2, "a panic after the resync asks again");
    }

    #[test]
    fn a_resync_makes_every_step_once_and_shows_the_document_only_when_the_view_differs() {
        let recovery = Recovery::default();
        for drifted in [false, true] {
            recovery.ask(|| ());
            let ran = RefCell::new(vec![]);
            let failed = recovery.resync(|| drifted, FOLLOWERS, |step| ran.borrow_mut().push(step));
            assert!(failed.is_empty());
            let first: &[Step<&str>] = if drifted { &[Step::ShowDocument] } else { &[] };
            assert_eq!(*ran.borrow(), [first, &ALWAYS].concat());
            ran.borrow_mut().clear();
            recovery.resync(|| true, FOLLOWERS, |step| ran.borrow_mut().push(step));
            assert!(ran.borrow().is_empty(), "the second resync had nothing due");
        }
    }

    #[test]
    fn a_step_that_panics_keeps_none_of_the_others_from_running() {
        let recovery = Recovery::default();
        recovery.ask(|| ());
        let ran = RefCell::new(vec![]);
        let failed = recovery.resync(
            || false,
            FOLLOWERS,
            |step| {
                assert_ne!(step, Step::Restart("colours"), "a bug in the colours");
                ran.borrow_mut().push(step);
            },
        );
        assert_eq!(failed, [Step::Restart("colours")]);
        let wanted: Vec<Step<&str>> = ALWAYS.into_iter().filter(|s| *s != Step::Restart("colours")).collect();
        assert_eq!(*ran.borrow(), wanted);
    }

    #[test]
    fn a_panic_while_the_resync_runs_asks_for_no_further_one() {
        let recovery = Recovery::default();
        let asked = Cell::new(0);
        recovery.ask(|| asked.set(asked.get() + 1));
        recovery.resync(
            || false,
            FOLLOWERS,
            |_| {
                recovery.guarded(
                    (),
                    || panic!("in a callback the resync caused"),
                    || asked.set(asked.get() + 1),
                );
            },
        );
        assert_eq!(asked.get(), 1);
        let ran = Cell::new(false);
        recovery.resync(|| false, FOLLOWERS, |_| ran.set(true));
        assert!(!ran.get(), "nothing was left due");
    }

    #[test]
    fn a_check_that_panics_counts_as_drifted() {
        let recovery = Recovery::default();
        recovery.ask(|| ());
        let ran = RefCell::new(vec![]);
        recovery.resync(
            || panic!("comparing the texts"),
            FOLLOWERS,
            |step| ran.borrow_mut().push(step),
        );
        assert_eq!(ran.borrow().first(), Some(&Step::ShowDocument));
    }
}
