//! What the shell reported about itself and what the delayed stage answered for the line typed in a session.

pub(crate) mod shell;

use std::cell::RefCell;

use ide_suggest::{Candidate, Completion};
use ide_terminal::ShellReport;

use self::shell::Shell;

/// What the delayed stage found for a line: its completion, with the dynamic sources, and every candidate at the
/// place of the word being typed, which scattered letters choose from.
#[derive(Debug, Clone)]
pub(crate) struct Later {
    pub(crate) line: String,
    pub(crate) completion: Completion,
    pub(crate) every: Vec<Candidate>,
}

/// What completes and suggests the line typed in a session, the field's or the one at the shell's prompt: what the
/// shell reported about itself and the delayed stage's last answer.
#[derive(Default)]
pub(crate) struct Completer {
    pub(crate) shell: RefCell<Shell>,
    /// The delayed stage's last answer, for Tab and the menu.
    pub(crate) later: RefCell<Option<Later>>,
    /// The line last asked the delayed stage about, so that the passes over one line ask once.
    pub(crate) asked: RefCell<Option<String>>,
}

impl Completer {
    pub(crate) fn report(&self, report: ShellReport) {
        self.shell.borrow_mut().report(report);
    }

    /// Whether the shell's folder is on another machine.
    pub(crate) fn remote(&self) -> bool {
        self.shell.borrow().remote
    }

    pub(crate) fn set_remote(&self, remote: bool) {
        self.shell.borrow_mut().remote = remote;
    }

    /// Whether the shell draws suggestions of its own, so the terminal draws none.
    pub(crate) fn own_suggestions(&self) -> bool {
        self.shell.borrow().own_suggestions
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn knows(&self, word: &str, folder: &std::path::Path, home: &std::path::Path) -> Option<bool> {
        self.shell.borrow_mut().knows(word, folder, home)
    }

    /// What the delayed stage answered for `text`, if it answered for that line.
    pub(crate) fn later_for(&self, text: &str) -> Option<Later> {
        self.later.borrow().as_ref().filter(|later| later.line == text).cloned()
    }

    pub(crate) fn forget_asked(&self) {
        self.asked.borrow_mut().take();
    }
}
