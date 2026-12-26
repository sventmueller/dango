//! What an editor knows about who changed its lines last (E86).

use std::path::PathBuf;
use std::rc::Rc;

use ide_git::{Blame, BlameCommit, CommitId};
use ide_ui_common::reading::Reading;
use objc2::rc::Retained;
use objc2_app_kit::NSPopover;

/// One file's blame at one commit, with where it is in its repository.
pub(crate) struct Loaded {
    pub(crate) repo_root: PathBuf,
    /// The file relative to the repository's root.
    pub(crate) relative: PathBuf,
    pub(crate) blame: Blame,
}

/// What an editor knows about its blame.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) held: Held,
    /// Whether the column before the line numbers shows.
    pub(crate) column: bool,
    pub(crate) popover: Option<Retained<NSPopover>>,
    /// Where the mouse rests over the blame at a line's end, which opens its popover after a pause.
    pub(crate) hover: Option<objc2_foundation::NSPoint>,
    /// The commit the popover is about, for its buttons.
    pub(crate) shown: Option<(Rc<Loaded>, BlameCommit)>,
}

impl State {
    /// Whether the popover is about `commit`, whose message may arrive after another line's popover opened.
    pub(crate) fn shows(&self, commit: &CommitId) -> bool {
        self.shown.as_ref().is_some_and(|(_, shown)| shown.hash == *commit)
    }
}

/// The blame an editor holds or waits for, of one file at one commit.
#[derive(Default)]
pub(crate) struct Held {
    /// The file and the commit the change marks compare with, and the read of its blame.
    pub(crate) reading: Reading<Option<Key>>,
    /// The blame of that file at that commit, once read.
    pub(crate) loaded: Option<Rc<Loaded>>,
    /// The last mapping of lines to committed lines, with the revision it belongs to, which the column keeps using
    /// while the marks catch up with typing; built once per answer of the marks, which takes the revision away.
    pub(crate) mapping: Option<(Option<ide_document::Revision>, Mapping)>,
}

impl Held {
    /// Holds the blame of `key` from now on, letting go of what belongs to another file or commit.
    pub(crate) fn follow(&mut self, key: &Key) {
        let same_file = self.reading.source().as_ref().is_some_and(|(path, _)| *path == key.0);
        if self.reading.point_at(Some(key.clone())) {
            self.loaded = None;
        }
        if !same_file {
            self.mapping = None;
        }
    }
}

/// A file and the commit its blame belongs to.
pub(crate) type Key = (PathBuf, String);

/// For each line of a text, counted from 0, its line in the committed file; `None` for one added or changed since.
pub(crate) type Mapping = Rc<[Option<usize>]>;

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(relative: &str) -> Rc<Loaded> {
        Rc::new(Loaded {
            repo_root: PathBuf::from("/repo"),
            relative: PathBuf::from(relative),
            blame: Blame::default(),
        })
    }

    #[test]
    fn a_message_belongs_only_to_the_commit_the_popover_is_about() {
        let commit = |digit: &str| CommitId::parse(&digit.repeat(40)).unwrap();
        let mut state = State::default();
        assert!(!state.shows(&commit("a")), "nothing shown");
        let shown = BlameCommit {
            hash: commit("b"),
            author: "Bea".into(),
            author_email: String::new(),
            author_time: 0,
            summary: String::new(),
        };
        state.shown = Some((loaded("a.rs"), shown));
        assert!(state.shows(&commit("b")));
        assert!(!state.shows(&commit("a")));
    }

    #[test]
    fn a_save_under_another_name_lets_go_of_the_old_files_blame() {
        let commit = "a".repeat(40);
        let mut held = Held::default();
        held.follow(&(PathBuf::from("/repo/old.rs"), commit.clone()));
        held.loaded = Some(loaded("old.rs"));
        held.mapping = Some((None, vec![Some(0)].into()));
        held.follow(&(PathBuf::from("/repo/new.rs"), commit));
        assert!(held.loaded.is_none() && held.mapping.is_none());
    }

    #[test]
    fn a_save_under_another_name_while_blame_is_read_reads_the_new_file() {
        let commit = "a".repeat(40);
        let mut held = Held::default();
        held.follow(&(PathBuf::from("/repo/old.rs"), commit.clone()));
        let old = held.reading.begin().unwrap();
        held.follow(&(PathBuf::from("/repo/new.rs"), commit));
        assert!(held.reading.begin().is_some());
        assert_eq!(held.reading.end(&old), ide_ui_common::reading::Ended::Stale);
    }

    #[test]
    fn another_commit_keeps_the_lines_until_the_marks_caught_up() {
        let path = PathBuf::from("/repo/old.rs");
        let mut held = Held::default();
        held.follow(&(path.clone(), "a".repeat(40)));
        held.loaded = Some(loaded("old.rs"));
        held.mapping = Some((None, vec![Some(0)].into()));
        held.follow(&(path, "b".repeat(40)));
        assert!(held.loaded.is_none() && held.mapping.is_some());
    }
}
