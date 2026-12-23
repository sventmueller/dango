//! Whether the user trusts a folder (E22), as the main thread asks the disk for it (E513): how long it waits, and what
//! comes of an answer that is late.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long the main thread waits for an answer, well past what a busy local disk takes.
pub const WAIT: Duration = Duration::from_millis(250);

/// How long it waits for a folder whose last answer came late.
const WAIT_AGAIN: Duration = Duration::from_millis(50);

/// The questions the disk has not answered yet, and the folders it answered late for.
#[derive(Default)]
pub struct Questions {
    /// Asked, not answered yet.
    out: RefCell<HashSet<PathBuf>>,
    slow: RefCell<HashSet<PathBuf>>,
    /// The folder whose late yes is being told, which the parts told ask about again.
    telling: RefCell<Option<PathBuf>>,
}

#[derive(Debug, PartialEq)]
pub enum Next {
    Known(bool),
    Ask(Duration),
}

impl Questions {
    pub fn next(&self, folder: &Path) -> Next {
        if self.telling.borrow().as_deref() == Some(folder) {
            return Next::Known(true);
        }
        if self.out.borrow().contains(folder) {
            return Next::Known(false);
        }
        Next::Ask(if self.slow.borrow().contains(folder) {
            WAIT_AGAIN
        } else {
            WAIT
        })
    }

    pub fn in_time(&self, folder: &Path) {
        self.slow.borrow_mut().remove(folder);
    }

    pub fn late(&self, folder: &Path) {
        self.out.borrow_mut().insert(folder.to_path_buf());
    }

    /// The late answer for `folder` came; whether the windows are to hear of it, which they do once for a folder that
    /// stays slow, as those told ask again.
    pub fn came(&self, folder: &Path, trusted: bool) -> bool {
        self.out.borrow_mut().remove(folder);
        self.slow.borrow_mut().insert(folder.to_path_buf()) && trusted
    }

    /// The user trusts `folder` now, so an answer still out for it is of before.
    pub fn granted(&self, folder: &Path) {
        self.out.borrow_mut().remove(folder);
    }

    pub fn telling<R>(&self, folder: &Path, tell: impl FnOnce() -> R) -> R {
        self.telling.replace(Some(folder.to_path_buf()));
        let _told = Told(self);
        tell()
    }
}

struct Told<'a>(&'a Questions);

impl Drop for Told<'_> {
    fn drop(&mut self) {
        drop(self.0.telling.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_whose_answer_is_out_is_not_trusted_and_not_asked_about_again() {
        let questions = Questions::default();
        let (slow, other) = (Path::new("/net/slow"), Path::new("/p"));
        assert_eq!(questions.next(slow), Next::Ask(WAIT));
        questions.late(slow);
        assert_eq!(questions.next(slow), Next::Known(false));
        assert_eq!(questions.next(other), Next::Ask(WAIT));
    }

    #[test]
    fn a_late_yes_is_told_once_while_the_folder_stays_slow() {
        let questions = Questions::default();
        let folder = Path::new("/net/slow");
        questions.late(folder);
        assert!(questions.came(folder, true));
        assert_eq!(questions.next(folder), Next::Ask(WAIT_AGAIN));
        questions.late(folder);
        assert!(!questions.came(folder, true), "those told asked again");
        questions.in_time(folder);
        questions.late(folder);
        assert!(questions.came(folder, true), "it was quick in between");
    }

    #[test]
    fn a_late_no_is_not_told() {
        let questions = Questions::default();
        questions.late(Path::new("/net/slow"));
        assert!(!questions.came(Path::new("/net/slow"), false));
    }

    #[test]
    fn a_yes_counts_only_for_its_folder_and_only_while_it_is_told() {
        let questions = Questions::default();
        let folder = Path::new("/net/slow");
        questions.telling(folder, || {
            assert_eq!(questions.next(folder), Next::Known(true));
            assert_eq!(questions.next(Path::new("/net/slow/below")), Next::Ask(WAIT));
        });
        assert_eq!(questions.next(folder), Next::Ask(WAIT));
        let lost = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            questions.telling(folder, || panic!("in a part"));
        }));
        assert!(lost.is_err());
        assert_eq!(questions.next(folder), Next::Ask(WAIT));
    }
}
