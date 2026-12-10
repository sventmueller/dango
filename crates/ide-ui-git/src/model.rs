//! The Git panel's model: what it shows for its folder, what runs, which rows are open, and how a refresh and
//! the opening of a row change that. It knows no AppKit; the panel's controller reads git and draws.

pub(crate) use ide_git::panel::{FileRow, Mark, Model, RowKey, Section};

use std::collections::{HashMap, HashSet};

use ide_git::{Branch, BranchStatus, Cancel, CommitId, Operation, Repository, StashApply, Status};

use super::text::Problem;

/// How many commits the graph shows at first, and how many more each time the user asks.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const HISTORY_PAGE: usize = 50;

/// What the panel can show for its folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Loading,
    /// The user does not trust the workspace, where the app starts no git.
    Untrusted,
    NoGit,
    NotRepository,
    /// A remote workspace whose user has not let it run programs on its server (E209).
    WaitsForServer,
    Ready,
    Failed(String),
}

/// Something running that keeps other operations from starting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Task {
    Commit,
    /// What is about to be committed or pushed is checked for secrets.
    #[cfg(feature = "secrets")]
    Scan,
    Fetch,
    Pull,
    Push,
    Switch,
    Continue,
    Abort,
    /// Changes go into the stash, or an entry comes back or goes.
    Stash,
    /// A new worktree is made for a branch.
    Worktree,
    /// A thread's worktree is taken over, kept as a branch or removed.
    #[cfg(feature = "worktrees")]
    TakeOver,
    /// A model writes the commit message (E88).
    #[cfg(feature = "messages")]
    Message,
}

pub(crate) struct Busy {
    pub(crate) task: Task,
    pub(crate) cancel: Option<Cancel>,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) phase: Phase,
    pub(crate) repo: Option<Repository>,
    pub(crate) branch: BranchStatus,
    pub(crate) branches: Vec<Branch>,
    /// Lines added and removed against HEAD; `None` when git could not count them.
    pub(crate) lines: Option<(usize, usize)>,
    /// The merge or rebase that stopped at conflicts.
    pub(crate) operation: Option<Operation>,
    /// The stash apply that stopped at conflicts.
    pub(crate) stash_apply: Option<StashApply>,
    /// The stash entries whose files show.
    pub(crate) open_stashes: HashSet<CommitId>,
    /// What stash entries changed, by commit, as far as read.
    pub(crate) stash_changes: HashMap<CommitId, Vec<ide_git::ChangedFile>>,
    /// The commit message a model writes or wrote (E88).
    #[cfg(feature = "messages")]
    pub(crate) message: super::message::MessageState,
    pub(crate) model: Model,
    pub(crate) collapsed: HashSet<Section>,
    /// The thread worktrees whose files show.
    #[cfg(feature = "worktrees")]
    pub(crate) open_trees: HashSet<std::path::PathBuf>,
    /// The commits whose files show.
    pub(crate) open_commits: HashSet<CommitId>,
    /// What commits changed, by hash, as far as read.
    pub(crate) commit_changes: HashMap<CommitId, ide_git::CommitChanges>,
    /// How many more pages of history the user asked for.
    pub(crate) more_pages: usize,
    pub(crate) busy: Option<Busy>,
    pub(crate) problem: Option<Problem>,
    /// The only rows the last refresh changed, when no other row did; the list then reloads just these.
    pub(crate) reload_only: Option<Vec<RowKey>>,
}

/// What a refresh read from git.
pub(crate) enum Loaded {
    NoGit,
    NotRepository,
    WaitsForServer,
    Failed(Problem),
    Ready {
        repo: Repository,
        status: Box<Status>,
        branches: Vec<Branch>,
        lines: Option<(usize, usize)>,
        /// The rows and the graph, built where git was read.
        model: Box<Model>,
        operation: Option<Operation>,
        /// The stash apply that waits at its conflicts.
        stash_apply: Option<Box<StashApply>>,
    },
}

/// What the controller reads when a row opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Read {
    /// The files a commit changed, by hash.
    CommitChanges(CommitId),
    /// The files a stash entry changed, by its commit.
    StashChanges(CommitId),
}

impl State {
    /// How many commits the graph reads.
    pub(crate) fn history_limit(&self) -> usize {
        HISTORY_PAGE * (self.more_pages + 1)
    }

    /// Takes what a refresh read; whether anything the panel shows changed.
    pub(crate) fn apply(&mut self, loaded: Loaded) -> bool {
        let was_ready = self.phase == Phase::Ready;
        self.reload_only = None;
        match loaded {
            Loaded::NoGit => (self.phase, self.repo) = (Phase::NoGit, None),
            Loaded::NotRepository => (self.phase, self.repo) = (Phase::NotRepository, None),
            Loaded::WaitsForServer => (self.phase, self.repo) = (Phase::WaitsForServer, None),
            Loaded::Failed(problem) if was_ready => self.problem = Some(problem),
            Loaded::Failed(problem) => (self.phase, self.repo) = (Phase::Failed(problem.message), None),
            Loaded::Ready {
                repo,
                status,
                branches,
                lines,
                model,
                operation,
                stash_apply: apply,
            } => {
                self.lines = lines;
                let model = *model;
                let apply = apply.map(|apply| *apply);
                if was_ready && self.shows_already(&model, &status.branch, &branches, &operation, &apply) {
                    // A change of trust dropped the repository found under the old policy.
                    self.repo = Some(repo);
                    return false;
                }
                let heads_alike = self.branch == status.branch
                    && self.branches == branches
                    && self.operation == operation
                    && self.stash_apply == apply;
                if was_ready && heads_alike {
                    self.reload_only = changed_files(&self.model, &model);
                }
                self.phase = Phase::Ready;
                self.operation = operation;
                self.stash_apply = apply;
                self.repo = Some(repo);
                self.branch = status.branch.clone();
                self.branches = branches;
                self.model = model;
                let kept: HashSet<&CommitId> = self.model.stashes.iter().map(|s| &s.hash).collect();
                self.open_stashes.retain(|hash| kept.contains(hash));
            }
        }
        if self.phase != Phase::Ready {
            self.model = Model::default();
        }
        self.forget_gone_changes();
        if self.model.conflicts.is_empty() && self.problem.as_ref().is_some_and(|p| p.conflicts) {
            self.problem = None;
        }
        true
    }

    /// Forgets what the commits and stash entries changed that the history and the stash no longer hold.
    fn forget_gone_changes(&mut self) {
        let commits: HashSet<&CommitId> = self.model.commits.iter().map(|c| &c.hash).collect();
        self.commit_changes.retain(|hash, _| commits.contains(hash));
        let stashes: HashSet<&CommitId> = self.model.stashes.iter().map(|s| &s.hash).collect();
        self.stash_changes.retain(|hash, _| stashes.contains(hash));
    }

    /// Takes what the commit `hash` changed, unless the history no longer holds it; whether it did.
    pub(crate) fn note_commit_changes(&mut self, hash: &CommitId, changes: ide_git::CommitChanges) -> bool {
        let held = self.model.commit(hash).is_some();
        if held {
            self.commit_changes.insert(hash.clone(), changes);
        }
        held
    }

    /// Takes what the stash entry `hash` changed, unless the stash no longer holds it; whether it did.
    pub(crate) fn note_stash_changes(&mut self, hash: &CommitId, files: Vec<ide_git::ChangedFile>) -> bool {
        let held = self.model.stash(hash).is_some();
        if held {
            self.stash_changes.insert(hash.clone(), files);
        }
        held
    }

    /// Whether a read that yields these rows, branch, branches and stopped operations is what the panel shows already.
    fn shows_already(
        &self,
        model: &Model,
        branch: &BranchStatus,
        branches: &[Branch],
        operation: &Option<Operation>,
        stash_apply: &Option<StashApply>,
    ) -> bool {
        self.model == *model
            && self.branch == *branch
            && self.branches == branches
            && self.operation == *operation
            && self.stash_apply == *stash_apply
    }

    /// The rows below `parent`, the sections for the top.
    pub(crate) fn children(&self, parent: Option<&RowKey>) -> Vec<RowKey> {
        match parent {
            None => self.model.sections().into_iter().map(RowKey::Section).collect(),
            Some(RowKey::Section(section)) => self.model.keys(*section),
            Some(RowKey::Worktree(path)) => self.model.tree_keys(path),
            Some(RowKey::Stash(hash)) => self.stash_changes.get(hash).map_or_else(Vec::new, |files| {
                files
                    .iter()
                    .map(|f| RowKey::StashFile(hash.clone(), f.path.clone()))
                    .collect()
            }),
            Some(RowKey::Commit(hash)) => self.commit_changes.get(hash).map_or_else(Vec::new, |changes| {
                changes
                    .files
                    .iter()
                    .map(|f| RowKey::CommitFile(hash.clone(), f.path.clone()))
                    .collect()
            }),
            _ => vec![],
        }
    }

    /// The keys of every row the panel has, open or not.
    pub(crate) fn all_keys(&self) -> std::collections::HashSet<RowKey> {
        let mut all = std::collections::HashSet::new();
        let mut pending = self.children(None);
        while let Some(key) = pending.pop() {
            pending.extend(self.children(Some(&key)));
            all.insert(key);
        }
        all
    }

    /// Whether the row of `key` can open.
    pub(crate) fn expandable(&self, key: &RowKey) -> bool {
        match key {
            RowKey::Section(_) | RowKey::Stash(_) | RowKey::Commit(_) => true,
            RowKey::Worktree(path) => !self.model.tree_keys(path).is_empty(),
            _ => false,
        }
    }

    /// Notes that the row of `key` opened or closed; what the controller has to read for it.
    pub(crate) fn expansion(&mut self, key: RowKey, expanded: bool) -> Option<Read> {
        match key {
            RowKey::Section(section) => {
                if expanded {
                    self.collapsed.remove(&section);
                } else {
                    self.collapsed.insert(section);
                }
            }
            #[cfg(feature = "worktrees")]
            RowKey::Worktree(path) => {
                if expanded {
                    self.open_trees.insert(path);
                } else {
                    self.open_trees.remove(&path);
                }
            }
            RowKey::Commit(hash) => {
                if expanded {
                    self.open_commits.insert(hash.clone());
                    return Some(Read::CommitChanges(hash));
                }
                self.open_commits.remove(&hash);
            }
            RowKey::Stash(hash) => {
                if expanded {
                    self.open_stashes.insert(hash.clone());
                    return Some(Read::StashChanges(hash));
                }
                self.open_stashes.remove(&hash);
            }
            _ => {}
        }
        None
    }
}

/// The file rows that changed from `old` to `new` when nothing else did and every section kept its files in their
/// order; `None` when more changed.
fn changed_files(old: &Model, new: &Model) -> Option<Vec<RowKey>> {
    let left_out_alike = [Section::Conflicts, Section::Staged, Section::Changes]
        .into_iter()
        .all(|section| old.left_out(section) == new.left_out(section));
    let rest_alike = old.worktrees == new.worktrees
        && old.stashes == new.stashes
        && old.commits == new.commits
        && old.graph == new.graph
        && old.more == new.more
        && left_out_alike;
    if !rest_alike {
        return None;
    }
    let mut keys = Vec::new();
    for (section, before, after) in [
        (Section::Conflicts, &old.conflicts, &new.conflicts),
        (Section::Staged, &old.staged, &new.staged),
        (Section::Changes, &old.changes, &new.changes),
    ] {
        if before.len() != after.len() || before.iter().zip(after).any(|(a, b)| a.path() != b.path()) {
            return None;
        }
        keys.extend(
            before
                .iter()
                .zip(after)
                .filter(|(a, b)| a != b)
                .map(|(_, b)| RowKey::File(section, b.path().to_path_buf())),
        );
    }
    Some(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_git::{Commit, Stash};

    /// A commit whose hash is `digit` forty times.
    fn id(digit: char) -> CommitId {
        CommitId::parse(&digit.to_string().repeat(40)).unwrap()
    }

    #[test]
    fn each_page_the_user_asked_for_reads_more_of_the_history() {
        assert_eq!(State::default().history_limit(), HISTORY_PAGE);
        let state = State {
            more_pages: 2,
            ..State::default()
        };
        assert_eq!(state.history_limit(), 3 * HISTORY_PAGE);
    }

    #[test]
    fn a_failure_after_a_good_read_keeps_the_list_and_shows_the_problem() {
        let mut state = State::default();
        assert!(state.apply(Loaded::Failed(Problem::plain("broken"))));
        assert_eq!(state.phase, Phase::Failed("broken".into()));
        state.phase = Phase::Ready;
        assert!(state.apply(Loaded::Failed(Problem::plain("again"))));
        assert_eq!(state.phase, Phase::Ready);
        assert_eq!(state.problem.as_ref().map(|p| p.message.as_str()), Some("again"));
        assert!(state.apply(Loaded::NoGit));
        assert_eq!(state.phase, Phase::NoGit);
        assert_eq!(state.model, Model::default());
    }

    #[test]
    fn opening_a_commit_or_stash_reads_its_files_and_closing_forgets_it() {
        let mut state = State::default();
        let commit = RowKey::Commit(id('a'));
        assert_eq!(
            state.expansion(commit.clone(), true),
            Some(Read::CommitChanges(id('a')))
        );
        assert!(state.open_commits.contains(&id('a')));
        assert_eq!(state.expansion(commit, false), None);
        assert!(state.open_commits.is_empty());
        assert_eq!(
            state.expansion(RowKey::Stash(id('5')), true),
            Some(Read::StashChanges(id('5')))
        );
        assert_eq!(state.expansion(RowKey::Section(Section::Staged), false), None);
        assert!(state.collapsed.contains(&Section::Staged));
        assert_eq!(state.expansion(RowKey::Section(Section::Staged), true), None);
        assert!(state.collapsed.is_empty());
    }

    fn commit(digit: char) -> Commit {
        Commit {
            hash: id(digit),
            parents: vec![],
            subject: String::new(),
            body: String::new(),
            author_name: String::new(),
            author_email: String::new(),
            author_time: 0,
            refs: vec![],
        }
    }

    fn stash(digit: char) -> Stash {
        Stash {
            index: 0,
            hash: id(digit),
            message: String::new(),
            time: 0,
        }
    }

    #[test]
    fn what_commits_and_stash_entries_changed_is_kept_only_while_the_panel_holds_them() {
        let mut state = State::default();
        state.model.commits = vec![commit('a'), commit('b')];
        state.model.stashes = vec![stash('5')];
        assert!(state.note_commit_changes(&id('a'), ide_git::CommitChanges::default()));
        assert!(state.note_commit_changes(&id('b'), ide_git::CommitChanges::default()));
        assert!(!state.note_commit_changes(&id('c'), ide_git::CommitChanges::default()));
        assert!(state.note_stash_changes(&id('5'), vec![]));
        assert!(!state.note_stash_changes(&id('6'), vec![]));
        state.model.commits = vec![commit('b')];
        state.forget_gone_changes();
        assert_eq!(state.commit_changes.keys().collect::<Vec<_>>(), [&id('b')]);
        assert_eq!(state.stash_changes.keys().collect::<Vec<_>>(), [&id('5')]);
        assert!(state.apply(Loaded::NoGit));
        assert!(state.commit_changes.is_empty());
        assert!(state.stash_changes.is_empty());
    }

    #[test]
    fn a_commit_shows_its_files_once_they_are_read() {
        let state = State::default();
        let commit = RowKey::Commit(id('a'));
        assert!(state.expandable(&commit));
        assert!(state.children(Some(&commit)).is_empty());
        assert!(!state.expandable(&RowKey::Worktree("/t".into())));
        assert!(!state.expandable(&RowKey::More));
        assert_eq!(state.children(None), vec![RowKey::Section(Section::Changes)]);
    }

    #[test]
    fn a_folder_that_is_no_repository_or_waits_for_its_server_drops_the_rows() {
        for loaded in [Loaded::NotRepository, Loaded::WaitsForServer] {
            let mut state = State {
                phase: Phase::Ready,
                ..State::default()
            };
            state.model.commits = vec![commit('a')];
            assert!(state.apply(loaded));
            assert!(matches!(state.phase, Phase::NotRepository | Phase::WaitsForServer));
            assert!(state.repo.is_none());
            assert_eq!(state.model, Model::default());
        }
        let mut failed = State::default();
        failed.model.commits = vec![commit('a')];
        assert!(failed.apply(Loaded::Failed(Problem::plain("no"))));
        assert_eq!(failed.model, Model::default(), "a first read that failed shows no rows");
    }

    #[test]
    fn a_problem_about_conflicts_goes_once_none_are_left_and_others_stay() {
        let mut state = State {
            problem: Some(Problem {
                conflicts: true,
                ..Problem::plain("merge stopped")
            }),
            ..State::default()
        };
        assert!(state.apply(Loaded::NoGit));
        assert!(state.problem.is_none());
        state.problem = Some(Problem::plain("push refused"));
        assert!(state.apply(Loaded::NotRepository));
        assert_eq!(state.problem.as_ref().map(|p| p.message.as_str()), Some("push refused"));
    }

    fn changed(path: &str) -> ide_git::ChangedFile {
        ide_git::ChangedFile {
            path: path.into(),
            change: ide_git::Change::Modified,
            from: None,
        }
    }

    #[test]
    fn an_open_commit_or_stash_lists_the_files_read_for_it() {
        let mut state = State::default();
        state.model.commits = vec![commit('a')];
        state.model.stashes = vec![stash('5')];
        assert!(state.note_commit_changes(
            &id('a'),
            ide_git::CommitChanges {
                files: vec![changed("src/a.rs"), changed("src/b.rs")],
                ..ide_git::CommitChanges::default()
            }
        ));
        assert!(state.note_stash_changes(&id('5'), vec![changed("notes.md")]));
        assert_eq!(
            state.children(Some(&RowKey::Commit(id('a')))),
            [
                RowKey::CommitFile(id('a'), "src/a.rs".into()),
                RowKey::CommitFile(id('a'), "src/b.rs".into())
            ]
        );
        assert_eq!(
            state.children(Some(&RowKey::Stash(id('5')))),
            [RowKey::StashFile(id('5'), "notes.md".into())]
        );
        let all = state.all_keys();
        assert!(all.contains(&RowKey::Section(Section::Commits)));
        assert!(all.contains(&RowKey::Section(Section::Stashes)));
        assert!(all.contains(&RowKey::StashFile(id('5'), "notes.md".into())));
        assert_eq!(
            all.len(),
            3 + 1 + 2 + 1 + 1,
            "three sections, a commit and its two files, a stash and its file"
        );
        assert!(
            state
                .children(Some(&RowKey::StashFile(id('5'), "notes.md".into())))
                .is_empty()
        );
    }

    #[test]
    fn only_sections_commits_stashes_and_worktrees_with_files_open() {
        let state = State::default();
        assert!(state.expandable(&RowKey::Section(Section::Changes)));
        assert!(state.expandable(&RowKey::Stash(id('5'))));
        assert!(!state.expandable(&RowKey::File(Section::Changes, "a.rs".into())));
        assert!(!state.expandable(&RowKey::Rest(Section::Changes)));
    }

    #[test]
    fn opening_a_file_row_reads_nothing_and_changes_nothing() {
        let mut state = State::default();
        assert_eq!(
            state.expansion(RowKey::File(Section::Changes, "a.rs".into()), true),
            None
        );
        assert_eq!(state.expansion(RowKey::More, true), None);
        assert!(state.collapsed.is_empty() && state.open_commits.is_empty() && state.open_stashes.is_empty());
        assert_eq!(state.expansion(RowKey::Stash(id('5')), false), None);
    }
}

#[cfg(test)]
mod reload_tests {
    use ide_git::{EntryKind, FileState, StatusEntry};

    use super::*;

    fn row(path: &str, mark: Mark) -> FileRow {
        FileRow {
            entry: StatusEntry {
                path: path.into(),
                kind: EntryKind::Ordinary,
                index: FileState::Unmodified,
                worktree: FileState::Modified,
                submodule: None,
            },
            mark,
        }
    }

    #[test]
    fn a_refresh_that_only_changes_files_reloads_just_their_rows() {
        let old = Model {
            changes: vec![row("a.rs", Mark::Modified), row("b.rs", Mark::Modified)],
            ..Model::default()
        };
        let mut new = old.clone();
        new.changes[1].mark = Mark::Deleted;
        assert_eq!(
            changed_files(&old, &new),
            Some(vec![RowKey::File(Section::Changes, "b.rs".into())])
        );
        new.changes.push(row("c.rs", Mark::Added));
        assert_eq!(changed_files(&old, &new), None, "a new file changes the list's shape");
        let mut more = old.clone();
        more.more = true;
        assert_eq!(
            changed_files(&old, &more),
            None,
            "a change past the files reloads everything"
        );
    }

    #[test]
    fn a_refresh_that_changes_nothing_reloads_no_row() {
        let old = Model {
            staged: vec![row("a.rs", Mark::Added)],
            changes: vec![row("b.rs", Mark::Modified)],
            ..Model::default()
        };
        assert_eq!(changed_files(&old, &old.clone()), Some(Vec::new()));
    }

    #[test]
    fn a_file_that_moved_or_a_new_stash_reloads_everything() {
        let old = Model {
            staged: vec![row("a.rs", Mark::Added)],
            ..Model::default()
        };
        let renamed = Model {
            staged: vec![row("z.rs", Mark::Added)],
            ..Model::default()
        };
        assert_eq!(changed_files(&old, &renamed), None);
        let mut stashed = old.clone();
        stashed.stashes.push(ide_git::Stash {
            index: 0,
            hash: ide_git::CommitId::parse(&"5".repeat(40)).unwrap(),
            message: String::new(),
            time: 0,
        });
        assert_eq!(changed_files(&old, &stashed), None);
    }

    #[test]
    fn changed_rows_in_several_sections_are_listed_section_by_section() {
        let old = Model {
            conflicts: vec![row("c.rs", Mark::Modified)],
            staged: vec![row("s.rs", Mark::Modified)],
            changes: vec![row("w.rs", Mark::Modified)],
            ..Model::default()
        };
        let mut new = old.clone();
        new.changes[0].mark = Mark::Deleted;
        new.conflicts[0].mark = Mark::Deleted;
        assert_eq!(
            changed_files(&old, &new),
            Some(vec![
                RowKey::File(Section::Conflicts, "c.rs".into()),
                RowKey::File(Section::Changes, "w.rs".into())
            ])
        );
    }
}
