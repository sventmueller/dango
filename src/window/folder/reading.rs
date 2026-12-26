//! Reading the window's folder off the main thread: the window shows at once, what asks for the folder meanwhile
//! waits for it in order, and an answer that comes after the window closed or took up another folder is dropped.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Duration;

use ide_core::lane::Answer;

use super::Folder;
use crate::project::Opened;
use crate::window::WindowController;

/// How long a window waits before it asks for its folder again when too many folders open at once.
const AGAIN: Duration = Duration::from_millis(200);

/// What the log calls the read.
const WHAT: &str = "opening a folder";

/// Whether the window's folder is still being read, and what waits for it.
pub(super) struct Reading<F> {
    /// Counts the folders the window took up, so that the answer for an earlier one is known as such.
    round: Cell<u64>,
    stage: RefCell<Stage<F>>,
}

enum Stage<F> {
    /// Nothing is being read: the folder is there, could not be read, or the window has none.
    Settled,
    /// The folder is being read, and these wait for it in the order they came.
    Loading(Vec<F>),
}

pub(super) type Waiting = Box<dyn FnOnce(&WindowController)>;

impl<F> Default for Reading<F> {
    fn default() -> Reading<F> {
        Reading {
            round: Cell::default(),
            stage: RefCell::new(Stage::Settled),
        }
    }
}

impl<F> Reading<F> {
    /// A folder is being read from now on, in place of any before; its round.
    fn begin(&self) -> u64 {
        self.end();
        self.stage.replace(Stage::Loading(Vec::new()));
        self.round.get()
    }

    /// The window lets its folder go: nothing is read for it any more and nothing waits.
    pub(super) fn end(&self) {
        self.round.set(self.round.get() + 1);
        // What waits may look at the window as it is dropped.
        let dropped = self.settle();
        drop(dropped);
    }

    fn is_loading(&self) -> bool {
        matches!(*self.stage.borrow(), Stage::Loading(_))
    }

    /// Whether the window still shows the folder it took up as its `round`-th.
    fn is_current(&self, round: u64) -> bool {
        self.round.get() == round
    }

    /// The folder is there, or cannot be read: what waited for it, in the order it came.
    fn settle(&self) -> Vec<F> {
        match self.stage.replace(Stage::Settled) {
            Stage::Loading(waiting) => waiting,
            Stage::Settled => Vec::new(),
        }
    }

    /// Keeps `f` until the folder is there; given back when nothing is being read.
    fn wait(&self, f: F) -> Result<(), F> {
        match &mut *self.stage.borrow_mut() {
            Stage::Loading(waiting) => waiting.push(f),
            Stage::Settled => return Err(f),
        }
        Ok(())
    }
}

impl Folder<'_> {
    /// Whether the window's folder is still being read; until then [`Folder::project_root`] says nothing.
    pub(crate) fn is_loading(&self) -> bool {
        self.state.reading.is_loading()
    }

    /// Runs `f` once the window's folder is read, at once when it is or when the window has none, and also when it
    /// could not be read. `f` is dropped when the window closes or takes up another folder before that.
    pub(crate) fn when_ready(&self, f: impl FnOnce(&WindowController) + 'static) {
        if let Err(f) = self.state.reading.wait(Box::new(f)) {
            f(self.controller);
        }
    }

    /// Reads the folder at `root`, which the window takes up as soon as it is there.
    pub(super) fn read(&self, root: PathBuf) {
        let round = self.state.reading.begin();
        self.read_as(round, root);
    }

    fn read_as(&self, round: u64, root: PathBuf) {
        let copy = crate::window::remote_of(self.controller).map(|remote| remote.watcher_hook());
        let (back, id) = (self.controller.context().back(), self.controller.id().get());
        let follows = (self.controller.context().beyond().folders)(back.clone());
        match crate::project::open_soon(root.clone(), copy, follows) {
            Ok(Answer::Now(opened)) => self.arrived(round, opened, false),
            Ok(Answer::Later(pending)) => pending.then(move |opened| {
                crate::util::main_soon(move || {
                    while_current(&back, id, round, |folder| folder.arrived(round, opened, true));
                });
            }),
            Err(_) => crate::util::main_after(AGAIN, move || {
                while_current(&back, id, round, |folder| folder.read_as(round, root));
            }),
        }
    }

    /// The folder the window took up as its `round`-th is `opened`; `late` when the window showed without it before.
    fn arrived(&self, round: u64, opened: Option<std::io::Result<Opened>>, late: bool) {
        match opened {
            Some(Ok(opened)) => self.take_up(opened, late),
            Some(Err(error)) => crate::diag::report(WHAT, error),
            None => crate::diag::report(WHAT, "reading it panicked"),
        }
        for waiting in self.state.reading.settle() {
            // One of them may have put another folder into the window.
            if !self.state.reading.is_current(round) {
                return;
            }
            waiting(self.controller);
        }
        if late && self.state.reading.is_current(round) {
            let cx = self.controller.context();
            cx.beyond().server_tabs.follow_all(cx);
            crate::window::record::changed();
        }
    }
}

/// Runs `f` with the folder of the window `id` if that is still the one it took up as its `round`-th. A quit has
/// written down what the next launch puts back, so nothing opens after it.
fn while_current(back: &crate::window::Back, id: u64, round: u64, f: impl FnOnce(Folder<'_>)) {
    back.with(|cx| {
        if let Some(controller) = cx.windows().get(id)
            && controller.folder().state.reading.is_current(round)
            && !cx.session().is_quitting()
        {
            f(controller.folder());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_asks_for_a_folder_being_read_waits_for_it_in_order() {
        let reading = Reading::default();
        assert_eq!(reading.wait("without a folder"), Err("without a folder"));
        let round = reading.begin();
        assert!(reading.is_loading());
        assert_eq!(reading.wait("tabs"), Ok(()));
        assert_eq!(reading.wait("terminal"), Ok(()));
        assert!(reading.is_current(round));
        assert_eq!(reading.settle(), ["tabs", "terminal"]);
        assert_eq!(reading.wait("later"), Err("later"));
        assert!(reading.settle().is_empty());
    }

    #[test]
    fn another_folder_leaves_the_first_ones_answer_and_what_waited_for_it_behind() {
        let reading = Reading::default();
        let first = reading.begin();
        assert_eq!(reading.wait("tabs"), Ok(()));
        let second = reading.begin();
        assert!(!reading.is_current(first) && reading.is_current(second));
        assert!(reading.is_loading());
        assert!(reading.settle().is_empty());
    }

    #[test]
    fn a_closed_folder_is_waited_for_no_more() {
        let reading = Reading::default();
        let round = reading.begin();
        assert_eq!(reading.wait("tabs"), Ok(()));
        reading.end();
        assert!(!reading.is_current(round) && !reading.is_loading());
        assert_eq!(reading.wait("tabs"), Err("tabs"));
    }
}
