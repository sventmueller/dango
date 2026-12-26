//! What the tab with a file's history knows without AppKit: its commits page by page, the chosen one, and when git is
//! read again.

use std::path::{Path, PathBuf};

use ide_git::{CommitId, FileCommit, FileHistory};

use crate::work::Source;
use ide_ui_common::reading::{Ended, Reading, Ticket};

/// How many commits a page of a file's history holds (E567).
pub(crate) const PAGE: usize = 100;

/// What choosing a row of the list asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    /// The diff of the commit now chosen.
    Commit,
    /// The next page.
    More,
    Nothing,
}

/// The commits of the file on view, below them a row for the next page while there is one, and the chosen commit.
#[derive(Debug, Default)]
pub(crate) struct Versions {
    history: FileHistory,
    /// How many pages follow the first.
    further: usize,
    chosen: Option<CommitId>,
    /// The commit asked for that no read has brought yet; the choice stays until one does.
    sought: Option<CommitId>,
    /// The row for the next page was chosen, so the commit that takes its place is chosen next.
    awaited: Option<usize>,
}

impl Versions {
    /// How many commits the next read asks for.
    pub(crate) fn limit(&self) -> usize {
        PAGE * (self.further + 1)
    }

    pub(crate) fn rows(&self) -> usize {
        self.history.commits.len() + usize::from(self.history.more)
    }

    /// The commit of `row`; none for the row of the next page.
    pub(crate) fn commit(&self, row: usize) -> Option<&FileCommit> {
        self.history.commits.get(row)
    }

    pub(crate) fn find(&self, hash: &CommitId) -> Option<&FileCommit> {
        self.history.commits.iter().find(|c| c.commit.hash == *hash)
    }

    pub(crate) fn chosen(&self) -> Option<&FileCommit> {
        self.commit(self.chosen_row()?)
    }

    pub(crate) fn chosen_row(&self) -> Option<usize> {
        let chosen = self.chosen.as_ref()?;
        self.history.commits.iter().position(|c| c.commit.hash == *chosen)
    }

    /// Whether the user chose the row for the next page, which is not there yet.
    pub(crate) fn awaits_page(&self) -> bool {
        self.awaited.is_some()
    }

    /// Chooses the commit `hash`; whether the list holds it, else the next read looks for it.
    pub(crate) fn choose(&mut self, hash: CommitId) -> bool {
        self.awaited = None;
        self.sought = Some(hash);
        self.choose_sought()
    }

    /// The commit the next read looks for, on however many pages.
    pub(crate) fn sought(&self) -> Option<&CommitId> {
        self.sought.as_ref()
    }

    fn choose_sought(&mut self) -> bool {
        let commits = &self.history.commits;
        let found = self
            .sought
            .take_if(|hash| commits.iter().any(|c| c.commit.hash == *hash));
        let is_there = found.is_some();
        self.chosen = found.or(self.chosen.take());
        is_there
    }

    /// The user chose `row`.
    pub(crate) fn pick(&mut self, row: usize) -> Choice {
        if let Some(commit) = self.commit(row) {
            let hash = commit.commit.hash.clone();
            self.awaited = None;
            if self.chosen.as_ref() == Some(&hash) {
                return Choice::Nothing;
            }
            self.chosen = Some(hash);
            self.sought = None;
            return Choice::Commit;
        }
        if !self.history.more || row != self.history.commits.len() {
            return Choice::Nothing;
        }
        self.awaited = Some(row);
        self.sought = None;
        if self.limit() > self.history.commits.len() {
            return Choice::Nothing;
        }
        self.further += 1;
        Choice::More
    }

    /// Takes what git gave: the chosen commit stays while the history holds it, else the newest is; whether the list
    /// shows other rows now.
    fn take(&mut self, history: FileHistory) -> bool {
        let changed = self.history != history;
        self.history = history;
        self.choose_sought();
        let arrived = self.awaited.filter(|row| self.commit(*row).is_some());
        if arrived.is_some() || !self.history.more {
            self.awaited = None;
        }
        let row = arrived.or_else(|| self.chosen_row()).unwrap_or(0);
        if let Some(commit) = self.commit(row) {
            self.chosen = Some(commit.commit.hash.clone());
        }
        changed
    }

    /// A read of `limit` commits that looked for `sought` is over: a commit it did not find is not in the history.
    fn read_through(&mut self, limit: usize, sought: Option<&CommitId>) {
        self.further = self.further.max((limit / PAGE).saturating_sub(1));
        if self.sought.as_ref() == sought {
            self.sought = None;
        }
    }

    /// The next page did not come, so its row can be chosen again.
    fn page_failed(&mut self) {
        self.further = self.history.commits.len().div_ceil(PAGE).saturating_sub(1);
        self.awaited = None;
    }
}

/// What a list was read from: the commit HEAD was at, how many commits were asked for, and the name HEAD knows the file
/// by while its rename is not committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Basis {
    pub(crate) head: Option<CommitId>,
    pub(crate) limit: usize,
    pub(crate) former: Option<PathBuf>,
}

/// What a read of a file's history found.
pub(crate) enum Found {
    /// What the list shows already.
    Same,
    History {
        /// The root of the file's repository.
        root: PathBuf,
        basis: Basis,
        history: FileHistory,
        /// The commit the read looked for.
        sought: Option<CommitId>,
    },
}

/// The list on view and where reading it stands.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) versions: Versions,
    /// The root of the file's repository and what the list was read from, once it was.
    read: Option<(PathBuf, Basis)>,
    /// The reads, one at a time and each for the trust and the place of its time.
    reading: Reading<Source>,
}

impl State {
    /// A read of `source` that starts now, with what the list was read from; while one runs, another follows it.
    pub(crate) fn begin_read(&mut self, source: Source) -> Option<(Ticket<Source>, Option<Basis>)> {
        let mut basis = self.read.as_ref().map(|(_, basis)| basis.clone());
        if self.reading.point_at(source) {
            basis = None;
        }
        Some((self.reading.begin()?, basis))
    }

    /// The read that [`State::begin_read`] started could not be queued.
    pub(crate) fn read_not_queued(&mut self) {
        self.reading.abandon();
        self.versions.page_failed();
    }

    /// The read `ticket` is over, with `now` what a read would be of by now.
    pub(crate) fn end_read(&mut self, ticket: &Ticket<Source>, now: Source) -> Ended {
        self.reading.end_at(ticket, now)
    }

    pub(crate) fn is_reading(&self) -> bool {
        self.reading.is_running()
    }

    /// Takes what a read `found`, or that it failed; whether the list shows other rows now.
    pub(crate) fn take(&mut self, found: Option<Found>) -> bool {
        match found {
            Some(Found::Same) => false,
            Some(Found::History {
                root,
                basis,
                history,
                sought,
            }) => {
                let changed = self.versions.take(history);
                self.versions.read_through(basis.limit, sought.as_ref());
                self.read = Some((root, basis));
                changed
            }
            None => {
                self.versions.page_failed();
                false
            }
        }
    }

    /// The root of the file's repository, once git was read.
    pub(crate) fn root(&self) -> Option<&Path> {
        self.read.as_ref().map(|(root, _)| root.as_path())
    }

    /// The file, relative to [`State::root`].
    pub(crate) fn path(&self) -> &Path {
        &self.versions.history.path
    }
}

/// The key of the tab with the history of `file`, which begins at the commit `start` where the current branch lacks it.
pub(crate) fn key(file: &Path, start: Option<&CommitId>) -> String {
    match start {
        Some(start) => format!("diff:history:{start}:{}", file.display()),
        None => format!("diff:history::{}", file.display()),
    }
}

#[cfg(test)]
mod tests;
