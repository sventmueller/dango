//! The calls of the terminal command that wait for the app (E564): each stands in a folder of its own, where the app
//! answers it once what it asked for is shown or its tabs are closed. `T` names a tab.

use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_core::lane::{DISK, InOrder};

pub mod request;

/// The file in a call's folder the command reads the app's answer from.
const ANSWER: &str = "answer";
/// How often the last answer is tried before the first one is taken back, and the pause between two tries.
const TRIES: u32 = 4;
const PAUSE: Duration = Duration::from_millis(100);

/// Where the command that called reads how it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply(PathBuf);

impl Reply {
    /// The answers to the call whose folder is `folder`.
    pub fn to(folder: &Path) -> Reply {
        Reply(folder.join(ANSWER))
    }

    /// Tells the command that this process took its call, so it can tell when the app ends without an answer.
    pub fn take(&self) {
        if let Err(error) = self.write("") {
            unanswered(&error);
        }
    }

    /// Ends the command with `code`, and with the message `why` if that is no success. The answer waits for room on
    /// a full disk lane, as the command waits for it without a limit (R211).
    pub fn end(&self, code: u8, why: &str) {
        let (reply, why) = (self.clone(), why.to_string());
        InOrder::new(&DISK).run(move || reply.write_end(code, &why));
    }

    /// Writes the last answer; where that fails for good, it takes the first one back, which ends the command as well
    /// and needs no room on a full disk.
    fn write_end(&self, code: u8, why: &str) {
        let answer = format!(" {code} {}", why.replace(['\n', '\r'], " "));
        let mut written = self.write(&answer);
        for _ in 1..TRIES {
            if written.is_ok() {
                break;
            }
            std::thread::sleep(PAUSE);
            written = self.write(&answer);
        }
        let Err(error) = written else { return };
        unanswered(&error);
        match std::fs::remove_file(&self.0) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => unanswered(&error),
            _ => {}
        }
    }

    fn write(&self, rest: &str) -> io::Result<()> {
        // The command takes its folder with it when the user ends it, and writing would make the folder again.
        if !self.0.parent().is_some_and(Path::is_dir) {
            return Ok(());
        }
        let line = format!("{}{rest}\n", std::process::id());
        ide_core::atomic_write::write_cache(&self.0, line.as_bytes())
    }
}

fn unanswered(error: &io::Error) {
    ide_core::diag::report("answering the terminal command", error);
}

/// One call of the command and the tabs it opened.
#[derive(Debug)]
struct Call<T> {
    reply: Reply,
    /// Whether the command waits for its tabs to close.
    waits: bool,
    /// The files whose tab is still to open.
    coming: Cell<usize>,
    open: RefCell<Vec<T>>,
    answered: Cell<bool>,
}

impl<T> Call<T> {
    fn end(&self, code: u8, why: &str) {
        if !self.answered.replace(true) {
            self.reply.end(code, why);
        }
    }

    fn settle(&self) {
        if self.coming.get() == 0 && (!self.waits || self.open.borrow().is_empty()) {
            self.end(0, "");
        }
    }
}

/// A file of a call on its way into a tab; let go of before that, it ends the command as failed.
#[derive(Debug)]
pub struct Coming<T> {
    call: Rc<Call<T>>,
    file: PathBuf,
    opened: bool,
}

impl<T> Coming<T> {
    /// The file shows in `tab`.
    pub fn opened(mut self, tab: T) {
        self.opened = true;
        self.call.coming.set(self.call.coming.get().saturating_sub(1));
        self.call.open.borrow_mut().push(tab);
        self.call.settle();
    }
}

impl<T> Drop for Coming<T> {
    fn drop(&mut self) {
        if !self.opened {
            self.call.end(1, &format!("{} did not open", self.file.display()));
        }
    }
}

/// The calls of the command not answered yet.
#[derive(Debug)]
pub struct Calls<T>(RefCell<Vec<Rc<Call<T>>>>);

impl<T> Default for Calls<T> {
    fn default() -> Calls<T> {
        Calls(RefCell::default())
    }
}

impl<T: PartialEq> Calls<T> {
    /// Takes up a call that shows `files`, which with `waits` ends once their tabs are closed; gives back one
    /// [`Coming`] for each.
    pub fn begin(&self, reply: Reply, waits: bool, files: &[PathBuf]) -> Vec<Coming<T>> {
        let call = Rc::new(Call {
            reply,
            waits,
            coming: Cell::new(files.len()),
            open: RefCell::new(Vec::new()),
            answered: Cell::new(false),
        });
        self.forget_answered();
        self.0.borrow_mut().push(Rc::clone(&call));
        files
            .iter()
            .map(|file| Coming {
                call: Rc::clone(&call),
                file: file.clone(),
                opened: false,
            })
            .collect()
    }

    /// `tab` closed, on whichever way (R211).
    pub fn closed(&self, tab: &T) {
        for call in self.0.borrow().iter() {
            let before = call.open.borrow().len();
            call.open.borrow_mut().retain(|open| open != tab);
            if call.open.borrow().len() < before {
                call.settle();
            }
        }
        self.forget_answered();
    }

    /// The app quits after the user agreed to it, which closes every tab; a call with a file still to open fails.
    pub fn quit(&self) {
        for call in self.0.take() {
            if call.coming.get() == 0 {
                call.end(0, "");
            } else {
                call.end(1, "the app quit before every file was open");
            }
        }
    }

    fn forget_answered(&self) {
        self.0.borrow_mut().retain(|call| !call.answered.get());
    }
}

#[cfg(test)]
mod tests {
    use ide_core::testing::{Scratch, scratch};

    use super::*;

    fn begun(name: &str, waits: bool, files: &[&str]) -> (Scratch, Calls<u8>, Vec<Coming<u8>>) {
        let folder = scratch(name);
        let calls = Calls::default();
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        let coming = calls.begin(Reply::to(folder.path()), waits, &files);
        (folder, calls, coming)
    }

    /// The app's answer in `folder` without its process, once the disk lane wrote what was queued before.
    pub(super) fn answer(folder: &Path) -> Option<String> {
        let (done, ran) = std::sync::mpsc::channel();
        DISK.try_run(move || done.send(()).unwrap()).unwrap();
        ran.recv().unwrap();
        let answer = std::fs::read_to_string(folder.join(ANSWER)).ok()?;
        let line = answer.strip_prefix(&std::process::id().to_string()).unwrap();
        Some(line.trim_end_matches('\n').to_string())
    }

    #[test]
    fn a_waiting_call_ends_with_the_last_of_its_tabs() {
        let (folder, calls, coming) = begun("calls-waits", true, &["/a", "/b"]);
        for (coming, tab) in coming.into_iter().zip([4, 5]) {
            coming.opened(tab);
        }
        calls.closed(&4);
        calls.closed(&6);
        assert_eq!(answer(&folder), None);
        calls.closed(&5);
        assert_eq!(answer(&folder).as_deref(), Some(" 0 "));
        assert!(calls.0.borrow().is_empty());
    }

    #[test]
    fn a_tab_closed_while_another_file_still_opens_does_not_end_the_call() {
        let (folder, calls, mut coming) = begun("calls-early", true, &["/a", "/b"]);
        coming.remove(0).opened(4);
        calls.closed(&4);
        assert_eq!(answer(&folder), None);
        coming.remove(0).opened(5);
        calls.closed(&5);
        assert_eq!(answer(&folder).as_deref(), Some(" 0 "));
    }

    #[test]
    fn a_call_that_does_not_wait_ends_once_its_file_shows() {
        let (folder, _calls, mut coming) = begun("calls-shows", false, &["/a"]);
        assert_eq!(answer(&folder), None);
        coming.remove(0).opened(4);
        assert_eq!(answer(&folder).as_deref(), Some(" 0 "));
    }

    #[test]
    fn a_file_that_does_not_open_ends_the_call_as_failed_for_good() {
        let (folder, calls, coming) = begun("calls-fails", true, &["/a\nb"]);
        drop(coming);
        calls.quit();
        assert_eq!(answer(&folder).as_deref(), Some(" 1 /a b did not open"));
    }

    #[test]
    fn quitting_ends_every_waiting_call() {
        let (folder, calls, mut coming) = begun("calls-quit", true, &["/a"]);
        coming.remove(0).opened(4);
        calls.quit();
        assert_eq!(answer(&folder).as_deref(), Some(" 0 "));
    }

    #[test]
    fn quitting_fails_a_call_whose_file_was_still_to_open() {
        for waits in [true, false] {
            let (folder, calls, mut coming) = begun("calls-quit-early", waits, &["/a", "/b"]);
            coming.remove(0).opened(4);
            calls.quit();
            drop(coming);
            assert_eq!(
                answer(&folder).as_deref(),
                Some(" 1 the app quit before every file was open")
            );
        }
    }

    #[test]
    fn a_last_answer_that_cannot_be_written_takes_the_first_one_back() {
        let (folder, _calls, mut coming) = begun("calls-unwritable", false, &["/a"]);
        let first = folder.join(ANSWER);
        // Every write through a link that leads nowhere fails, and removing it works, as on a full disk.
        std::os::unix::fs::symlink(folder.join("gone/answer"), &first).unwrap();
        coming.remove(0).opened(4);
        assert_eq!(answer(&folder), None);
        assert!(std::fs::symlink_metadata(&first).is_err());
    }

    #[test]
    fn a_command_the_user_ended_gets_no_folder_made_again() {
        let (folder, _calls, mut coming) = begun("calls-gone", false, &["/a"]);
        std::fs::remove_dir_all(folder.path()).unwrap();
        coming.remove(0).opened(4);
        assert_eq!(answer(&folder), None);
        assert!(!folder.path().exists());
    }
}
