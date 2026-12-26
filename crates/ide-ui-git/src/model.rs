//! The Git panel's model: what it shows for its folder, what runs, which rows are open, and how a refresh and
//! the opening of a row change that. It knows no AppKit; the panel's controller reads git and draws.

pub(crate) use ide_git::panel::{FileRow, Mark, Model, RowKey, Section};

mod notice;
mod open;

pub(crate) use notice::Notice;
pub(crate) use open::{OpenRows, Read};

use std::collections::{HashMap, HashSet};

use ide_git::{Branch, BranchStatus, Cancel, CommitId, Operation, Repository, StashApply, Status};

use super::text::Problem;
use splat_i18n::tf;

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
    /// A remote workspace whose user has not let it run programs on its server.
    WaitsForServer,
    Ready,
    Failed(String),
}

/// Which branches the graph shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    /// The one HEAD is on, with its upstream.
    #[default]
    Current,
    All,
}

/// The commits a refresh reads: the newest `limit` of the branches of `scope`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Newest {
    pub(crate) limit: usize,
    pub(crate) scope: Scope,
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
    Tag,
    CherryPick,
    Revert,
    /// Changes go into the stash, or an entry comes back or goes.
    Stash,
    /// A new worktree is made for a branch.
    Worktree,
    /// A thread's worktree is taken over, kept as a branch or removed.
    #[cfg(feature = "worktrees")]
    TakeOver,
    /// A model writes the commit message.
    #[cfg(feature = "messages")]
    Message,
}

pub(crate) struct Busy {
    pub(crate) task: Task,
    pub(crate) cancel: Option<Cancel>,
    /// What the progress row says while a model writes the commit message.
    #[cfg(feature = "messages")]
    pub(crate) note: String,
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
    /// What stash entries changed, by commit, as far as read.
    pub(crate) stash_changes: HashMap<CommitId, Vec<ide_git::ChangedFile>>,
    pub(crate) model: Model,
    pub(crate) open: OpenRows,
    /// What commits changed, by hash, as far as read.
    pub(crate) commit_changes: HashMap<CommitId, ide_git::CommitChanges>,
    /// Which branches the graph shows.
    pub(crate) scope: Scope,
    /// How many more pages of history the user asked for.
    pub(crate) more_pages: usize,
    pub(crate) busy: Option<Busy>,
    pub(crate) notice: Notice,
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
        unread: Unread,
    },
}

/// What git did not give although the rest of a refresh was read; the panel keeps what it had of it.
#[derive(Debug, Default)]
pub(crate) struct Unread {
    pub(crate) branches: bool,
    pub(crate) history: bool,
    pub(crate) worktrees: bool,
    pub(crate) stashes: bool,
    pub(crate) operation: bool,
    pub(crate) stash_apply: bool,
    /// Why, for the first of them.
    pub(crate) reason: Option<Problem>,
}

impl Unread {
    /// What `read` gave, or nothing and why; the second is whether it is missing.
    pub(crate) fn take<T: Default>(&mut self, read: ide_git::Result<T>) -> (T, bool) {
        match read {
            Ok(found) => (found, false),
            Err(error) => {
                self.reason.get_or_insert_with(|| super::text::problem(&error));
                (T::default(), true)
            }
        }
    }

    /// What the panel says about it; `None` when nothing is missing.
    fn problem(self) -> Option<Problem> {
        self.reason.map(|reason| Problem {
            message: tf("Die Liste ist unvollständig oder veraltet. {}", &[&reason.message]),
            conflicts: false,
            ..reason
        })
    }
}

impl State {
    pub(crate) fn history_limit(&self) -> usize {
        HISTORY_PAGE * (self.more_pages + 1)
    }

    /// Whether git is read and nothing runs.
    pub(crate) fn is_free(&self) -> bool {
        self.phase == Phase::Ready && self.busy.is_none()
    }

    /// The commits the next refresh reads.
    pub(crate) fn newest(&self) -> Newest {
        Newest {
            limit: self.history_limit(),
            scope: self.scope,
        }
    }

    /// Has the graph show `scope`, from its first page on.
    pub(crate) fn choose_scope(&mut self, scope: Scope) {
        self.scope = scope;
        self.more_pages = 0;
    }

    /// Marks `task` as running and takes the shown problem away, or refuses when something else runs or git is not
    /// ready.
    pub(crate) fn begin(&mut self, task: Task, cancel: Option<Cancel>) -> bool {
        if self.busy.is_some() || self.phase != Phase::Ready {
            return false;
        }
        self.busy = Some(Busy {
            task,
            cancel,
            #[cfg(feature = "messages")]
            note: String::new(),
        });
        self.notice.show(None);
        true
    }

    /// Takes what a refresh read; whether anything the panel shows changed.
    pub(crate) fn apply(&mut self, loaded: Loaded) -> bool {
        let was_ready = self.phase == Phase::Ready;
        self.reload_only = None;
        match loaded {
            Loaded::NoGit => (self.phase, self.repo) = (Phase::NoGit, None),
            Loaded::NotRepository => (self.phase, self.repo) = (Phase::NotRepository, None),
            Loaded::WaitsForServer => (self.phase, self.repo) = (Phase::WaitsForServer, None),
            Loaded::Failed(problem) if was_ready => {
                self.notice.note_unread(Some(problem));
            }
            Loaded::Failed(problem) => (self.phase, self.repo) = (Phase::Failed(problem.message), None),
            Loaded::Ready {
                repo,
                status,
                mut branches,
                lines,
                model,
                mut operation,
                stash_apply: apply,
                unread,
            } => {
                self.lines = lines;
                let mut model = *model;
                let mut apply = apply.map(|apply| *apply);
                if was_ready {
                    self.keep_unread(&unread, &mut model);
                    if unread.branches {
                        branches.clone_from(&self.branches);
                    }
                    if unread.operation {
                        operation = self.operation;
                    }
                    if unread.stash_apply {
                        apply.clone_from(&self.stash_apply);
                    }
                }
                let told = self.notice.note_unread(unread.problem());
                if was_ready && self.shows_already(&model, &status.branch, &branches, &operation, &apply) {
                    // A change of trust dropped the repository found under the old policy.
                    self.repo = Some(repo);
                    if told {
                        self.reload_only = Some(Vec::new());
                    }
                    return told;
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
                self.open.keep_stashes(|hash| kept.contains(hash));
            }
        }
        if self.phase != Phase::Ready {
            self.model = Model::default();
        }
        self.forget_gone_changes();
        if self.model.conflicts.is_empty() {
            self.notice.conflicts_gone();
        }
        true
    }

    /// Puts the rows `unread` says git did not give into `model` as they are now.
    fn keep_unread(&self, unread: &Unread, model: &mut Model) {
        if unread.history {
            model.commits.clone_from(&self.model.commits);
            model.graph.clone_from(&self.model.graph);
            model.more = self.model.more;
        }
        if unread.branches {
            model.has_branches = self.model.has_branches;
        }
        if unread.worktrees {
            model.worktrees.clone_from(&self.model.worktrees);
        }
        if unread.stashes {
            model.stashes.clone_from(&self.model.stashes);
        }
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

    pub(crate) fn expandable(&self, key: &RowKey) -> bool {
        match key {
            RowKey::Section(_) | RowKey::Stash(_) | RowKey::Commit(_) => true,
            RowKey::Worktree(path) => !self.model.tree_keys(path).is_empty(),
            _ => false,
        }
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
    fn other_branches_start_at_the_first_page_again() {
        let mut state = State {
            more_pages: 2,
            ..State::default()
        };
        state.choose_scope(Scope::All);
        let newest = Newest {
            limit: HISTORY_PAGE,
            scope: Scope::All,
        };
        assert_eq!(state.newest(), newest);
    }

    #[test]
    fn a_failure_after_a_good_read_keeps_the_list_and_shows_the_problem() {
        let mut state = State::default();
        assert!(state.apply(Loaded::Failed(Problem::plain("broken"))));
        assert_eq!(state.phase, Phase::Failed("broken".into()));
        state.phase = Phase::Ready;
        assert!(state.apply(Loaded::Failed(Problem::plain("again"))));
        assert_eq!(state.phase, Phase::Ready);
        assert_eq!(state.notice.shown().map(|p| p.message.as_str()), Some("again"));
        assert!(state.apply(Loaded::NoGit));
        assert_eq!(state.phase, Phase::NoGit);
        assert_eq!(state.model, Model::default());
    }

    #[test]
    fn one_task_runs_at_a_time_and_only_once_git_is_ready() {
        let mut state = State::default();
        assert!(!state.begin(Task::Fetch, None), "nothing is read yet");
        state.phase = Phase::Ready;
        state.notice.show(Some(Problem::plain("push refused")));
        assert!(state.begin(Task::Fetch, None));
        assert!(state.notice.shown().is_none(), "a new task takes the old problem away");
        assert!(!state.begin(Task::Commit, None));
        assert_eq!(state.busy.as_ref().map(|busy| busy.task), Some(Task::Fetch));
        state.busy = None;
        assert!(state.begin(Task::Commit, None));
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
        let mut state = State::default();
        state.notice.show(Some(Problem {
            conflicts: true,
            ..Problem::plain("merge stopped")
        }));
        assert!(state.apply(Loaded::NoGit));
        assert!(state.notice.shown().is_none());
        state.notice.show(Some(Problem::plain("push refused")));
        assert!(state.apply(Loaded::NotRepository));
        assert_eq!(state.notice.shown().map(|p| p.message.as_str()), Some("push refused"));
    }

    #[test]
    fn rows_git_did_not_give_stay_and_the_panel_says_why() {
        let mut state = State::default();
        state.model.commits = vec![commit('a')];
        state.model.stashes = vec![stash('5')];
        let mut unread = Unread::default();
        let (commits, missing) = unread.take(Err::<Vec<Commit>, _>(ide_git::Error::TimedOut));
        unread.history = missing;
        assert!(commits.is_empty() && missing);
        let mut model = Model::default();
        state.keep_unread(&unread, &mut model);
        assert_eq!(model.commits, state.model.commits);
        assert!(model.stashes.is_empty(), "what was read as empty is empty");

        assert!(state.notice.note_unread(unread.problem()));
        let shown = state.notice.shown().cloned().unwrap();
        assert!(
            shown
                .message
                .contains(&crate::text::problem(&ide_git::Error::TimedOut).message)
        );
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

    #[test]
    fn the_problem_of_a_failed_refresh_goes_once_git_reads_again() {
        let mut state = State {
            phase: Phase::Ready,
            ..State::default()
        };
        state.apply(Loaded::Failed(Problem::plain("again")));
        assert!(state.notice.shown().is_some());
        state.notice.note_unread(None);
        assert!(state.notice.shown().is_none(), "a good refresh takes it away");
    }
}
