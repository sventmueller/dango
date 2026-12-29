//! Whose content stands in the context of each thread (docs/phase-42.md, E648). A mark goes along with what is read,
//! handed on or resumed, and only the user takes it off.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use ide_core::{LockRepairing, atomic_write};

use crate::rights::Marks;

/// The marks of the threads this server began, by the thread's id.
pub struct Threads {
    file: PathBuf,
    known: Mutex<BTreeMap<String, Marks>>,
}

/// What counts for a thread from before anyone kept marks.
const EARLIER: Marks = Marks {
    private: false,
    foreign: true,
};

impl Threads {
    pub fn open(file: PathBuf) -> std::io::Result<Threads> {
        let known = Mutex::new(atomic_write::read_json(&file)?.unwrap_or_default());
        Ok(Threads { file, known })
    }

    fn known(&self) -> MutexGuard<'_, BTreeMap<String, Marks>> {
        self.known.lock_repairing("the marks of the threads", |_| {})
    }

    pub fn of(&self, thread: &str) -> Marks {
        self.known().get(thread).copied().unwrap_or(EARLIER)
    }

    /// Notes that `thread` begins: with nothing in it, or with the conversation of the thread `earlier`.
    pub fn begin(&self, thread: &str, resumes: bool, earlier: Option<&str>) {
        let marks = if resumes {
            earlier.map_or(EARLIER, |earlier| self.of(earlier))
        } else {
            Marks::default()
        };
        self.change(|known| {
            let is_new = !known.contains_key(thread);
            if is_new {
                known.insert(thread.to_owned(), marks);
            }
            is_new
        });
    }

    /// Notes that content with `marks` comes into the context of `thread`.
    pub fn add(&self, thread: &str, marks: Marks) {
        self.change(|known| {
            let kept = known.entry(thread.to_owned()).or_insert(EARLIER);
            let next = kept.with(marks);
            let grew = next != *kept;
            *kept = next;
            grew
        });
    }

    /// Notes that content of the thread `from` comes into the context of `to`.
    pub fn pass(&self, from: &str, to: &str) {
        self.add(to, self.of(from));
    }

    /// Notes that `to` takes over from the thread `from`, maybe before it begins.
    pub fn follow(&self, from: &str, to: &str) {
        let marks = self.of(from);
        self.change(|known| {
            let kept = known.get(to).copied();
            let next = kept.unwrap_or_default().with(marks);
            known.insert(to.to_owned(), next);
            kept != Some(next)
        });
    }

    /// Takes the marks off `thread`, as the user looked at what stands in it.
    pub fn lift(&self, thread: &str) {
        self.change(|known| known.insert(thread.to_owned(), Marks::default()) != Some(Marks::default()));
    }

    fn change(&self, change: impl FnOnce(&mut BTreeMap<String, Marks>) -> bool) {
        let mut known = self.known();
        if change(&mut known)
            && let Err(error) = atomic_write::write_json(&self.file, &*known)
        {
            ide_core::diag::report("keeping the marks of the threads", error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIVATE: Marks = Marks {
        private: true,
        foreign: false,
    };

    #[test]
    fn marks_go_along_and_stay_until_the_user_takes_them_off() {
        let folder = ide_core::testing::scratch("marks");
        let file = folder.path().join("marks.json");
        let threads = Threads::open(file.clone()).unwrap();
        threads.begin("own", false, None);
        assert!(threads.of("own").is_none(), "a thread with the user's own code alone");
        assert_eq!(threads.of("unknown"), EARLIER);
        threads.begin("resumed", true, None);
        assert_eq!(threads.of("resumed"), EARLIER);

        threads.begin("source", false, None);
        threads.add("source", PRIVATE);
        threads.pass("source", "own");
        threads.begin("next", true, Some("own"));
        threads.begin("next", false, None);
        let threads = Threads::open(file).unwrap();
        assert_eq!((threads.of("own"), threads.of("next")), (PRIVATE, PRIVATE));
        threads.follow("own", "handed");
        threads.begin("handed", false, None);
        assert_eq!(threads.of("handed"), PRIVATE, "told before it began");
        threads.lift("own");
        assert!(threads.of("own").is_none() && threads.of("next") == PRIVATE);
    }
}
