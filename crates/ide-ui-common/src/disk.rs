//! Questions to the disk from the main thread: whether a path is there, what it is, where it leads. Each runs on a
//! lane, and the main thread waits for it only as long as a local disk takes, since a network volume that hangs
//! answers never (E513). An answer in time is there at once; a later one comes back to the main thread by itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_core::LockRepairing;
use ide_core::lane::{Answer, Lane, READS};
use ide_core::main_thread::{main_soon, marker};
use objc2::MainThreadMarker;

/// How long the main thread waits for an answer, short enough that no frame is late for it.
const WAIT: Duration = Duration::from_millis(4);

/// What the log calls the memory of [`RealPaths`].
const KNOWN: &str = "the resolved paths";

/// What `question` finds on `lane`, if it does in time; `None` for a disk that takes longer, whose answer is dropped.
pub fn asked_within<T: Send + 'static>(
    lane: &'static Lane,
    question: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    match lane.ask_within(WAIT, question) {
        Ok(Answer::Now(found)) => found,
        Ok(Answer::Later(_)) | Err(_) => None,
    }
}

/// Hands what `question` finds on `lane` to `then` on the main thread: before this returns if it does in time, else
/// once it is there. Whether the lane took the question; without that, or if `question` panics, `then` never runs, and
/// the log says so of `what`.
pub fn asked<T: Send + 'static>(
    lane: &'static Lane,
    what: &'static str,
    question: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(T) + Send + 'static,
) -> bool {
    let deliver = move |found: Option<T>| match found {
        Some(found) => then(found),
        None => ide_core::diag::report(what, "asking the disk panicked"),
    };
    match lane.ask_within(WAIT, question) {
        Ok(Answer::Now(found)) => deliver(found),
        Ok(Answer::Later(pending)) => pending.then(move |found| main_soon(move || deliver(found))),
        Err(refused) => {
            ide_core::diag::report(what, format!("the lane took no question: {refused:?}"));
            return false;
        }
    }
    true
}

/// As [`asked`] for a `then` that holds what only the main thread may touch, such as a caller's own callback.
pub fn asked_here<T: Send + 'static>(
    mtm: MainThreadMarker,
    lane: &'static Lane,
    what: &'static str,
    question: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(T) + 'static,
) -> bool {
    let then = MainThreadBound::new(then, mtm);
    asked(lane, what, question, move |found| {
        if let Some(mtm) = marker() {
            then.into_inner(mtm)(found);
        }
    })
}

/// Whether there is no file at `path`; a disk that takes too long to say counts as having it.
pub fn file_gone(path: &Path) -> bool {
    let path = path.to_path_buf();
    asked_within(&READS, move || path.is_file()) == Some(false)
}

/// Whether there is no folder at `path`; a disk that takes too long to say counts as having it.
pub fn folder_gone(path: &Path) -> bool {
    let path = path.to_path_buf();
    asked_within(&READS, move || path.is_dir()) == Some(false)
}

/// `path` with its links resolved; as given where it does not exist or the disk takes too long to say.
pub fn real_path(path: &Path) -> PathBuf {
    let wanted = path.to_path_buf();
    asked_within(&READS, move || wanted.canonicalize().ok())
        .flatten()
        .unwrap_or_else(|| path.to_path_buf())
}

/// Which of `held` is the place `path` names: the one of the same name, else one that links lead to the same place.
pub fn same_place(path: &Path, held: &[PathBuf]) -> Option<usize> {
    if let Some(at) = held.iter().position(|held| held == path) {
        return Some(at);
    }
    if held.is_empty() {
        return None;
    }
    let (path, held) = (path.to_path_buf(), held.to_vec());
    asked_within(&READS, move || {
        let real = path.canonicalize().ok()?;
        held.iter()
            .position(|held| held.canonicalize().is_ok_and(|held| held == real))
    })
    .flatten()
}

/// The paths looked up so far with their links resolved, for what compares the same few folders again and again. The
/// disk is asked once for each; until it answers, and while a path does not exist, the path stands for itself.
#[derive(Debug, Default)]
pub struct RealPaths(Arc<Mutex<HashMap<PathBuf, Option<PathBuf>>>>);

impl RealPaths {
    /// `path` with its links resolved, as far as that is known.
    pub fn resolve(&self, path: &Path) -> PathBuf {
        self.resolve_within(WAIT, path)
    }

    fn resolve_within(&self, wait: Duration, path: &Path) -> PathBuf {
        {
            let mut known = self.0.lock_or_reset(KNOWN);
            match known.get(path) {
                Some(Some(real)) => return real.clone(),
                Some(None) => return path.to_path_buf(),
                None => known.insert(path.to_path_buf(), None),
            };
        }
        let (known, wanted) = (self.0.clone(), path.to_path_buf());
        let asking = READS.ask_within(wait, move || {
            let real = wanted.canonicalize().ok();
            let mut known = known.lock_or_reset(KNOWN);
            match &real {
                Some(real) => known.insert(wanted, Some(real.clone())),
                None => known.remove(&wanted),
            };
            real
        });
        match asking {
            Ok(Answer::Now(Some(Some(real)))) => real,
            Ok(_) => path.to_path_buf(),
            Err(_) => {
                self.0.lock_or_reset(KNOWN).remove(path);
                path.to_path_buf()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Instant;

    use ide_core::testing::Scratch;

    use super::*;

    /// A lane whose only thread waits until the returned sender goes, as on a volume that hangs.
    fn hung(lane: &'static Lane) -> std::sync::mpsc::Sender<()> {
        let (release, held) = channel::<()>();
        let (tell, begun) = channel();
        lane.try_run(move || {
            tell.send(()).unwrap();
            let _ = held.recv();
        })
        .unwrap();
        begun.recv().unwrap();
        release
    }

    #[test]
    fn an_answer_in_time_is_there_before_the_question_returns() {
        static LANE: Lane = Lane::new("test-asked", 1, 4);
        let (sender, answers) = channel();
        // A loaded machine may miss the wait, but not every time.
        let in_time = (0..200).any(|n| {
            let sender = sender.clone();
            assert!(asked(&LANE, "a test", move || n, move |n| sender.send(n).unwrap()));
            answers.try_recv() == Ok(n)
        });
        assert!(in_time);
    }

    #[test]
    fn a_volume_that_hangs_holds_the_asking_thread_up_only_briefly() {
        static LANE: Lane = Lane::new("test-hung", 1, 1);
        let release = hung(&LANE);
        let start = Instant::now();
        let mut answer = Some(true);
        while start.elapsed() < Duration::from_secs(5) && answer.is_some() {
            answer = asked_within(&LANE, || true);
        }
        assert_eq!(answer, None);
        assert!(start.elapsed() < Duration::from_secs(5));
        drop(release);
    }

    #[test]
    fn a_lane_that_is_full_takes_no_question_and_says_so() {
        static LANE: Lane = Lane::new("test-full", 1, 1);
        let release = hung(&LANE);
        while LANE.try_run(|| ()).is_ok() {}
        assert!(!asked(&LANE, "a test", || (), |()| panic!("nobody asked")));
        drop(release);
    }

    #[test]
    fn a_linked_name_is_the_same_place() {
        let scratch = Scratch::new("disk-same-place");
        let (real, linked) = (scratch.path().join("real"), scratch.path().join("linked"));
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &linked).unwrap();
        let elsewhere = scratch.path().join("elsewhere");
        let held = [elsewhere.clone(), real.clone()];
        assert_eq!(same_place(&real, &held), Some(1));
        assert_eq!(same_place(&elsewhere, &held), Some(0), "also one that is not there");
        let found = std::iter::repeat_with(|| same_place(&linked, &held)).take(200);
        assert_eq!(found.flatten().next(), Some(1));
        assert_eq!(same_place(&scratch.path().join("absent"), &held), None);
    }

    #[test]
    fn a_path_is_looked_up_once_and_again_only_while_it_is_not_there() {
        let scratch = Scratch::new("disk-real-paths");
        let (real, linked) = (scratch.path().join("real"), scratch.path().join("linked"));
        let paths = RealPaths::default();
        let long = Duration::from_secs(5);
        assert_eq!(paths.resolve_within(long, &linked), linked, "not there yet");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &linked).unwrap();
        let real = real.canonicalize().unwrap();
        assert_eq!(paths.resolve_within(long, &linked), real);
        std::fs::remove_file(&linked).unwrap();
        assert_eq!(paths.resolve(&linked), real, "known by now");
    }
}
