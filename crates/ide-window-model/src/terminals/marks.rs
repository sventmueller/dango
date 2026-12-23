//! The problems failed commands printed, by terminal (E349): each terminal is a source of its own, a run of the same
//! command in the same folder replaces its marks, a successful one takes them away, and so does closing the terminal.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::problems::Marked;

/// The marks of every terminal.
#[derive(Default)]
pub struct Marks {
    runs: RefCell<HashMap<u64, Vec<Run>>>,
}

/// What a terminal reports of a command that finished; nothing marked by one that succeeded.
#[derive(Debug, Clone)]
pub struct Report {
    /// The terminal's program and the command's block in it.
    pub session: u64,
    pub block: u64,
    pub command: String,
    pub folder: PathBuf,
    pub marks: Vec<(PathBuf, Marked)>,
}

/// The last run of one command in one folder of a terminal.
#[derive(Debug)]
struct Run {
    command: String,
    folder: PathBuf,
    /// The terminal's program and its block in it, so that a report the work lane hands over late does not replace a
    /// newer one.
    session: u64,
    block: u64,
    /// Its problems by file; none after a successful run.
    by_file: BTreeMap<PathBuf, Vec<Marked>>,
}

impl Marks {
    /// Takes in what view `view` reported of a command; the files whose marks changed, sorted.
    pub fn take(&self, view: u64, finished: Report) -> Vec<PathBuf> {
        let mut all = self.runs.borrow_mut();
        let runs = all.entry(view).or_default();
        if runs.iter().any(|run| run.session > finished.session) {
            return Vec::new();
        }
        let mut changed: Vec<PathBuf> = Vec::new();
        runs.retain_mut(|run| {
            let older = run.session < finished.session;
            if older {
                changed.extend(std::mem::take(&mut run.by_file).into_keys());
            }
            !older
        });
        let at = runs
            .iter()
            .position(|run| run.command == finished.command && run.folder == finished.folder);
        if at.is_some_and(|at| runs[at].block >= finished.block) {
            return changed;
        }
        changed.extend(at.into_iter().flat_map(|at| runs.remove(at).by_file.into_keys()));
        let mut by_file: BTreeMap<PathBuf, Vec<Marked>> = BTreeMap::new();
        for (path, mark) in finished.marks {
            by_file.entry(path).or_default().push(mark);
        }
        changed.extend(by_file.keys().cloned());
        runs.push(Run {
            command: finished.command,
            folder: finished.folder,
            session: finished.session,
            block: finished.block,
            by_file,
        });
        changed.sort();
        changed.dedup();
        changed
    }

    /// Forgets the marks of view `view`; the files that had any, sorted.
    pub fn forget(&self, view: u64) -> Vec<PathBuf> {
        let runs = self.runs.borrow_mut().remove(&view).unwrap_or_default();
        let mut files: Vec<PathBuf> = runs.into_iter().flat_map(|run| run.by_file.into_keys()).collect();
        files.sort();
        files.dedup();
        files
    }

    /// What view `view` marks in `path`.
    pub fn marks(&self, view: u64, path: &Path) -> Vec<Marked> {
        self.runs.borrow().get(&view).map_or_else(Vec::new, |runs| {
            runs.iter()
                .filter_map(|run| run.by_file.get(path))
                .flatten()
                .cloned()
                .collect()
        })
    }

    /// What every terminal marks in the files below `root`, by file, for the Problems panel (E369).
    pub fn below(&self, root: &Path) -> Vec<(PathBuf, Marked)> {
        self.runs
            .borrow()
            .values()
            .flatten()
            .flat_map(|run| run.by_file.iter())
            .filter(|(path, _)| path.starts_with(root))
            .flat_map(|(path, marks)| marks.iter().map(|mark| (path.clone(), mark.clone())))
            .collect()
    }

    /// The views that mark anything in `path`.
    pub fn views_marking(&self, path: &Path) -> Vec<u64> {
        self.runs
            .borrow()
            .iter()
            .filter(|(_, runs)| runs.iter().any(|run| run.by_file.contains_key(path)))
            .map(|(view, _)| *view)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(block: u64, command: &str, files: &[&str]) -> Report {
        let mark = Marked {
            line: 3,
            column: Some(2),
            warning: false,
            message: "oops".into(),
        };
        Report {
            session: 1,
            block,
            command: command.into(),
            folder: PathBuf::from("/work"),
            marks: files.iter().map(|file| (PathBuf::from(file), mark.clone())).collect(),
        }
    }

    #[test]
    fn a_rerun_replaces_the_marks_of_its_command_and_a_success_clears_them() {
        let problems = Marks::default();
        let (a, b) = (Path::new("/work/a.rs"), Path::new("/work/b.rs"));
        assert_eq!(problems.take(1, run(10, "cargo build", &["/work/a.rs"])), [a]);
        assert_eq!(problems.take(1, run(11, "cargo test", &["/work/b.rs"])), [b]);
        assert_eq!(problems.marks(1, a).len(), 1);
        assert_eq!(
            problems.take(1, run(12, "cargo build", &["/work/b.rs"])),
            [a, b],
            "the build's marks moved from a to b"
        );
        assert!(problems.marks(1, a).is_empty());
        assert_eq!(problems.marks(1, b).len(), 2, "the build's and the test's");
        assert_eq!(problems.take(1, run(13, "cargo build", &[])), [b]);
        assert_eq!(problems.marks(1, b).len(), 1, "the test's stay");
        assert!(
            problems.take(1, run(12, "cargo build", &["/work/a.rs"])).is_empty(),
            "a report that comes late replaces nothing newer"
        );
        assert_eq!(problems.views_marking(b), [1]);
        assert_eq!(problems.below(Path::new("/work")).len(), 1);
        assert!(problems.below(Path::new("/elsewhere")).is_empty());
        assert_eq!(problems.forget(1), [b]);
        assert!(problems.views_marking(b).is_empty());
    }

    #[test]
    fn a_restarted_terminal_drops_the_marks_of_its_program_before_and_its_late_reports() {
        let problems = Marks::default();
        let a = Path::new("/work/a.rs");
        assert_eq!(problems.take(1, run(10, "cargo build", &["/work/a.rs"])), [a]);
        let restarted = Report {
            session: 2,
            ..run(1, "cargo build", &["/work/a.rs"])
        };
        assert_eq!(problems.take(1, restarted), [a]);
        assert_eq!(
            problems.marks(1, a).len(),
            1,
            "the new program's block 1 counts though 10 came before"
        );
        assert!(
            problems.take(1, run(11, "cargo build", &[])).is_empty(),
            "the program before reports nothing anymore"
        );
        assert_eq!(problems.marks(1, a).len(), 1);
    }
}
