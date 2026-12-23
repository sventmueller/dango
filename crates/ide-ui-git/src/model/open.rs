//! Which rows of the Git list stand open, kept over a refresh: sections unless the user closed them, commits, stash
//! entries and thread worktrees once the user opened them.

use std::collections::HashSet;

use ide_git::CommitId;
use ide_ui_common::panel::Fold;

use super::{RowKey, Section};

/// What the controller reads when a row opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Read {
    /// The files a commit changed, by hash.
    CommitChanges(CommitId),
    /// The files a stash entry changed, by its commit.
    StashChanges(CommitId),
}

#[derive(Default)]
pub(crate) struct OpenRows {
    collapsed: HashSet<Section>,
    #[cfg(feature = "worktrees")]
    trees: HashSet<std::path::PathBuf>,
    commits: HashSet<CommitId>,
    stashes: HashSet<CommitId>,
}

impl OpenRows {
    /// Notes that the row of `key` opened or closed; what the controller has to read for it.
    pub(crate) fn note(&mut self, key: RowKey, open: bool) -> Option<Read> {
        match key {
            RowKey::Section(section) => put(&mut self.collapsed, section, !open),
            #[cfg(feature = "worktrees")]
            RowKey::Worktree(path) => put(&mut self.trees, path, open),
            RowKey::Commit(hash) => {
                put(&mut self.commits, hash.clone(), open);
                return open.then_some(Read::CommitChanges(hash));
            }
            RowKey::Stash(hash) => {
                put(&mut self.stashes, hash.clone(), open);
                return open.then_some(Read::StashChanges(hash));
            }
            _ => {}
        }
        None
    }

    pub(crate) fn is_open(&self, key: &RowKey) -> bool {
        match key {
            RowKey::Section(section) => !self.collapsed.contains(section),
            #[cfg(feature = "worktrees")]
            RowKey::Worktree(path) => self.trees.contains(path),
            RowKey::Commit(hash) => self.commits.contains(hash),
            RowKey::Stash(hash) => self.stashes.contains(hash),
            _ => false,
        }
    }

    /// How the row of `key` stands after a reload.
    pub(crate) fn fold(&self, key: &RowKey) -> Fold {
        match key {
            key if self.is_open(key) => Fold::Open,
            RowKey::Section(_) => Fold::Kept,
            _ => Fold::Leaf,
        }
    }

    /// Forgets the stash entries `kept` does not know.
    pub(crate) fn keep_stashes(&mut self, kept: impl FnMut(&CommitId) -> bool) {
        self.stashes.retain(kept);
    }
}

fn put<T: Eq + std::hash::Hash>(set: &mut HashSet<T>, value: T, held: bool) {
    if held {
        set.insert(value);
    } else {
        set.remove(&value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(digit: char) -> CommitId {
        CommitId::parse(&digit.to_string().repeat(40)).unwrap()
    }

    #[test]
    fn opening_a_commit_or_stash_reads_its_files_and_closing_forgets_it() {
        let mut open = OpenRows::default();
        let commit = RowKey::Commit(id('a'));
        assert_eq!(open.note(commit.clone(), true), Some(Read::CommitChanges(id('a'))));
        assert_eq!(open.fold(&commit), Fold::Open);
        assert_eq!(open.note(commit.clone(), false), None);
        assert_eq!(open.fold(&commit), Fold::Leaf);
        let stash = RowKey::Stash(id('5'));
        assert_eq!(open.note(stash.clone(), true), Some(Read::StashChanges(id('5'))));
        open.keep_stashes(|_| false);
        assert!(!open.is_open(&stash), "a dropped entry is forgotten");
    }

    #[test]
    fn a_section_stands_open_until_the_user_closes_it_and_then_stays_as_it_is() {
        let mut open = OpenRows::default();
        let staged = RowKey::Section(Section::Staged);
        assert_eq!(open.fold(&staged), Fold::Open);
        assert_eq!(open.note(staged.clone(), false), None);
        assert_eq!(open.fold(&staged), Fold::Kept);
        assert_eq!(open.note(staged.clone(), true), None);
        assert_eq!(open.fold(&staged), Fold::Open);
    }

    #[test]
    fn opening_a_file_row_reads_nothing_and_changes_nothing() {
        let mut open = OpenRows::default();
        for key in [RowKey::File(Section::Changes, "a.rs".into()), RowKey::More] {
            assert_eq!(open.note(key.clone(), true), None);
            assert_eq!(open.fold(&key), Fold::Leaf);
        }
    }
}
