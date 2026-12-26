//! When a Git panel reads git and what each read starts from, and the read itself, which runs on the git lane.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;
use ide_git::{Git, Policy, Repository, Status, StatusOptions};

use super::model::{Loaded, Model, Newest, Scope, Unread};
use super::text::problem;
use super::work::{self, Source};
use ide_ui_common::reading::{Reading, Ticket};

/// When the panel reads git: changes on disk on view once they settled, others once something of the panel shows,
/// one read at a time; and the ages of the commits, said again every minute while the page shows.
#[derive(Default)]
pub(crate) struct Watch {
    /// A read waits for changes on disk to settle.
    pub(crate) scheduled: Cell<bool>,
    /// The reads, one at a time and each for the trust and the place of its time.
    pub(crate) reading: RefCell<Reading<Source>>,
    /// Git changed something while nothing of the panel showed, so it reads git again once something does.
    pub(crate) unread: Cell<bool>,
    /// Whether the ages of the commits are said again every minute, which only a panel on view does.
    pub(crate) ages: Cell<bool>,
    /// What changed since the last read began, which the next one reads.
    pub(crate) pending: RefCell<Pending>,
    /// The last status read, which a read of only the files that changed merges into; used on the git lane.
    pub(crate) base: Arc<Mutex<Option<Base>>>,
}

/// What changed since a read began.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Pending {
    /// Anything may have: the whole status is read.
    #[default]
    Everything,
    /// Only these files changed, and the status of only them is merged into the last one.
    Files(BTreeSet<PathBuf>),
}

impl Pending {
    /// Notes that `files` changed; so many that a read of only them would not pay make it everything.
    pub(crate) fn add(&mut self, files: &[PathBuf]) {
        if let Pending::Files(known) = self {
            known.extend(files.iter().cloned());
            if known.len() >= ide_git::MOST_SCOPED_PATHS {
                *self = Pending::Everything;
            }
        }
    }
}

/// The last status read and what it was read for.
pub(crate) struct Base {
    root: PathBuf,
    policy: Policy,
    options: StatusOptions,
    status: Status,
}

impl Watch {
    /// The next read reads the whole status, as after anything the panel did itself.
    pub(crate) fn read_everything(&self) {
        *self.pending.borrow_mut() = Pending::Everything;
    }

    /// Notes that a read waits for changes on disk to settle; whether it has to be scheduled, which it does not while
    /// one waits already.
    pub(crate) fn schedule_once(&self) -> bool {
        !self.scheduled.replace(true)
    }

    /// A read of `source` that starts now; none while one runs, after which another one follows.
    pub(crate) fn begin_read(&self, source: Source) -> Option<Ticket<Source>> {
        self.scheduled.set(false);
        if self.reading.borrow_mut().point_at(source) {
            self.read_everything();
        }
        self.reading.borrow_mut().begin()
    }

    /// Git may not run: the read that waited for changes to settle does not start, and what one under way finds is
    /// dropped.
    pub(crate) fn give_up(&self) {
        self.scheduled.set(false);
        self.drop_read();
    }

    /// Drops what the read under way finds; the next one reads everything, as that one took what had changed.
    pub(crate) fn drop_read(&self) {
        self.reading.borrow_mut().abandon();
        self.read_everything();
    }
}

/// What changed since the last read, and that read's status.
pub(crate) struct Since {
    pub(crate) pending: Pending,
    pub(crate) base: Arc<Mutex<Option<Base>>>,
}

impl Since {
    /// A read with nothing to start from.
    #[cfg(test)]
    fn nothing() -> Since {
        Since {
            pending: Pending::Everything,
            base: Arc::default(),
        }
    }

    /// Drops the last status, so that the next read reads the whole one.
    fn forget(&self) {
        *self.base.lock_or_reset("git status base") = None;
    }

    /// The status of `repo` read with `options`: of only the files that changed, merged into the last status, where
    /// that one fits and git on this Mac can tell; else the whole status.
    fn status(&self, repo: &Repository, there: bool, options: StatusOptions) -> ide_git::Result<Status> {
        let mut base = self.base.lock_or_reset("git status base");
        let fits = |base: &&Base| {
            base.root == repo.root() && base.policy == repo.policy() && base.options == options && !there
        };
        let scoped = match (&self.pending, base.as_ref().filter(fits)) {
            (Pending::Files(files), Some(last)) => {
                let files: Vec<PathBuf> = files.iter().cloned().collect();
                // The whole read below takes its place and tells the user what git still refuses then.
                ide_git::status_of_paths(repo, &last.status, options, &files).unwrap_or_else(|error| {
                    ide_core::diag::report("git status of the changed files", &error);
                    None
                })
            }
            _ => None,
        };
        let status = match scoped {
            Some(status) => status,
            None => repo.status(options).inspect_err(|_| *base = None)?,
        };
        *base = Some(Base {
            root: repo.root().to_path_buf(),
            policy: repo.policy(),
            options,
            status: status.clone(),
        });
        Ok(status)
    }
}

/// Everything the panel shows, with the `newest` commits, read on the git lane as `at` says, and its rows and graph.
pub(crate) fn load(root: &Path, at: &work::At, status: StatusOptions, newest: Newest, since: &Since) -> Loaded {
    let git = work::git().map(|git| git.at(&at.place));
    let Some(Some(git)) = git else {
        since.forget();
        return if git.is_none() {
            Loaded::NoGit
        } else {
            Loaded::WaitsForServer
        };
    };
    read(&git, root, at.policy, status, newest, since)
}

/// What [`read_repository`] reads; a read that ends before the status forgets the last one, as it took the files that
/// changed since.
fn read(git: &Git, root: &Path, policy: Policy, status: StatusOptions, newest: Newest, since: &Since) -> Loaded {
    let loaded = read_repository(git, root, policy, status, newest, since);
    if !matches!(loaded, Loaded::Ready { .. }) {
        since.forget();
    }
    loaded
}

fn read_repository(
    git: &Git,
    root: &Path,
    policy: Policy,
    status: StatusOptions,
    newest: Newest,
    since: &Since,
) -> Loaded {
    if git.program().is_none() {
        return Loaded::NoGit;
    }
    let repo = match git.discover(root, policy) {
        Ok(repo) => repo,
        Err(ide_git::Error::NotARepository { .. }) => return Loaded::NotRepository,
        Err(ide_git::Error::GitMissing) => return Loaded::NoGit,
        Err(error) => return Loaded::Failed(problem(&error)),
    };
    let status = match since.status(&repo, git.is_there(), status) {
        Ok(status) => status,
        Err(error) => return Loaded::Failed(problem(&error)),
    };
    let mut unread = Unread::default();
    let branches;
    (branches, unread.branches) = unread.take(repo.branches());
    let (lines, _) = unread.take(ide_git::uncommitted_lines(&repo).map(Some));
    let log;
    (log, unread.history) = unread.take(match newest.scope {
        Scope::Current => repo.history(newest.limit, status.branch.upstream.as_deref()),
        Scope::All => repo.history_of_branches(newest.limit),
    });
    let operation;
    (operation, unread.operation) = unread.take(repo.operation());
    // A remote workspace has no worktrees of its own yet (phase 16), and a worktree is told by its branches.
    #[cfg(feature = "worktrees")]
    let worktrees = if git.is_there() || unread.branches {
        unread.worktrees = unread.branches;
        Vec::new()
    } else {
        let worktrees;
        (worktrees, unread.worktrees) = unread.take(crate::worktrees::read(git, &repo, root, &branches));
        worktrees
    };
    #[cfg(not(feature = "worktrees"))]
    let worktrees = Vec::new();
    let stashes;
    (stashes, unread.stashes) = unread.take(repo.stashes().list());
    let stash_apply;
    (stash_apply, unread.stash_apply) = unread.take(repo.stashes().waiting());
    let mut model = Box::new(Model::new(&status, log, worktrees, stashes, newest.limit));
    model.has_branches = !branches.is_empty();
    // The rows hold what the panel shows; the entries, which a large tree has by the thousand, stay off the main thread.
    let status = Status {
        entries: Vec::new(),
        ..status
    };
    Loaded::Ready {
        stash_apply: stash_apply.map(Box::new),
        repo,
        status: Box::new(status),
        branches,
        lines,
        model,
        operation,
        unread,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Phase, Section};
    use ide_ui_common::reading::Ended;

    const TEN: Newest = Newest {
        limit: 10,
        scope: Scope::Current,
    };

    #[test]
    fn a_read_is_scheduled_once_until_it_starts() {
        let watch = Watch::default();
        assert!(watch.schedule_once());
        assert!(!watch.schedule_once());
        assert!(watch.begin_read(Source::default()).is_some());
        assert!(watch.schedule_once());
    }

    #[test]
    fn a_read_asked_for_while_one_runs_follows_it() {
        let watch = Watch::default();
        let first = watch.begin_read(Source::default()).unwrap();
        assert!(watch.begin_read(Source::default()).is_none());
        let over = watch.reading.borrow_mut().end(&first);
        assert_eq!(over, Ended::Current { again: true });
        assert!(watch.begin_read(Source::default()).is_some());
    }

    #[test]
    fn what_was_read_before_the_trust_changed_is_dropped_and_everything_is_read_anew() {
        let trusted = || {
            let at = work::At {
                policy: Policy::Trusted,
                place: ide_git::Where::Here,
            };
            at.source(Path::new("/r"))
        };
        let nothing = || Pending::Files(BTreeSet::new());
        let watch = Watch::default();
        let ended = |ticket: &Ticket<Source>| watch.reading.borrow_mut().end(ticket);
        let late = watch.begin_read(Source::default()).unwrap();
        watch.pending.replace(nothing());
        let read = watch.begin_read(trusted()).expect("the old read is no hindrance");
        assert_eq!(watch.pending.replace(nothing()), Pending::Everything);
        assert_eq!(ended(&late), Ended::Stale);
        watch.drop_read();
        assert_eq!(ended(&read), Ended::Stale, "it was given up");
        assert_eq!(watch.pending.take(), Pending::Everything);
    }

    #[test]
    fn files_gather_until_a_read_and_too_many_or_anything_else_read_everything() {
        let mut pending = Pending::Files(BTreeSet::new());
        pending.add(&[PathBuf::from("/r/a"), PathBuf::from("/r/b")]);
        pending.add(&[PathBuf::from("/r/a")]);
        assert_eq!(pending, Pending::Files(["/r/a".into(), "/r/b".into()].into()));
        let many: Vec<PathBuf> = (0..ide_git::MOST_SCOPED_PATHS)
            .map(|n| format!("/r/{n}").into())
            .collect();
        pending.add(&many);
        assert_eq!(pending, Pending::Everything);
        pending.add(&[PathBuf::from("/r/a")]);
        assert_eq!(pending, Pending::Everything, "nothing narrows it again before a read");
        assert_eq!(
            Watch::default().pending.take(),
            Pending::Everything,
            "the first read reads everything"
        );
    }

    #[test]
    fn a_read_of_the_changed_files_starts_from_the_last_status_and_keeps_its_own() {
        let scratch = ide_core::testing::scratch("git-panel-scoped");
        let root = scratch.join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let environment = vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOME".to_string(), scratch.to_string_lossy().into_owned()),
            ("GIT_CONFIG_GLOBAL".to_string(), "/dev/null".to_string()),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ];
        let made = std::process::Command::new("/usr/bin/git")
            .args(["init", "--quiet"])
            .current_dir(&root)
            .env_clear()
            .envs(environment.clone())
            .status()
            .unwrap();
        assert!(made.success());
        std::fs::write(root.join("a.txt"), "a").unwrap();
        let git = Git::new(&ide_process::Supervisor::new(), environment);
        let repo = git.discover(&root, Policy::Trusted).unwrap();
        let options = StatusOptions::default();
        let base = Arc::new(Mutex::new(None));
        let since = |pending| Since {
            pending,
            base: base.clone(),
        };
        let first = since(Pending::Files(BTreeSet::new()))
            .status(&repo, false, options)
            .unwrap();
        assert_eq!(first.entries.len(), 1, "without a last status the whole one is read");
        std::fs::write(root.join("b.txt"), "b").unwrap();
        let file = Pending::Files([root.join("b.txt")].into());
        let second = since(file).status(&repo, false, options).unwrap();
        assert_eq!(second, repo.status(options).unwrap());
        let kept = base.lock().unwrap().as_ref().map(|base| base.status.clone());
        assert_eq!(kept, Some(second));
    }

    #[test]
    fn a_read_that_ends_early_leaves_no_status_to_merge_into() {
        let base = Arc::new(Mutex::new(Some(Base {
            root: PathBuf::from("/r"),
            policy: Policy::Trusted,
            options: StatusOptions::default(),
            status: Status::default(),
        })));
        let since = Since {
            pending: Pending::Files([PathBuf::from("/r/a")].into()),
            base: base.clone(),
        };
        let scratch = ide_core::testing::scratch("git-panel-early");
        let environment = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        let git = Git::new(&ide_process::Supervisor::new(), environment);
        let options = StatusOptions::default();
        let loaded = read(&git, &scratch, Policy::Trusted, options, TEN, &since);
        assert!(!matches!(loaded, Loaded::Ready { .. }));
        assert!(base.lock().unwrap().is_none(), "the files the read took are not lost");
    }

    #[test]
    fn a_read_the_trust_forbids_can_be_scheduled_again() {
        let watch = Watch::default();
        assert!(watch.schedule_once());
        watch.give_up();
        assert!(watch.schedule_once());
    }

    #[test]
    fn an_untracked_folder_is_one_row_however_many_files_it_holds() {
        let scratch = ide_core::testing::scratch("git-panel-untracked");
        let root = scratch.join("repo");
        let home = scratch.join("home");
        std::fs::create_dir_all(root.join("node_modules/a/b")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let environment = vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("GIT_CONFIG_GLOBAL".to_string(), "/dev/null".to_string()),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ];
        let made = std::process::Command::new("/usr/bin/git")
            .args(["init", "--quiet"])
            .current_dir(&root)
            .env_clear()
            .envs(environment.clone())
            .status()
            .unwrap();
        assert!(made.success());
        for n in 0..50 {
            std::fs::write(root.join(format!("node_modules/a/b/{n}.js")), "x").unwrap();
        }
        std::fs::write(root.join("top.txt"), "x").unwrap();
        let git = Git::new(&ide_process::Supervisor::new(), environment);
        let status = StatusOptions {
            untracked: ide_git::Untracked::Folders,
            ignored: false,
        };
        let Loaded::Ready { model, .. } = read(&git, &root, Policy::Untrusted, status, TEN, &Since::nothing()) else {
            panic!("the panel did not read the repository");
        };
        let rows: Vec<&Path> = model.changes.iter().map(|row| row.path()).collect();
        assert_eq!(rows, [Path::new("node_modules/"), Path::new("top.txt")]);
        assert!(model.changes[0].is_folder() && !model.changes[1].is_folder());
    }

    #[test]
    fn the_graph_of_a_branch_without_commits_stays_while_there_is_another() {
        let scratch = ide_core::testing::scratch("git-panel-orphan");
        let root = scratch.join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let environment = vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOME".to_string(), scratch.to_string_lossy().into_owned()),
            ("GIT_CONFIG_GLOBAL".to_string(), "/dev/null".to_string()),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ];
        let identity = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        let run = |args: &[&str]| {
            let made = std::process::Command::new("/usr/bin/git")
                .args(identity)
                .args(args)
                .current_dir(&root)
                .env_clear()
                .envs(environment.clone())
                .status()
                .unwrap();
            assert!(made.success(), "{args:?}");
        };
        let git = Git::new(&ide_process::Supervisor::new(), environment.clone());
        let sections = |scope| {
            let (status, newest) = (StatusOptions::default(), Newest { limit: 10, scope });
            match read(&git, &root, Policy::Trusted, status, newest, &Since::nothing()) {
                Loaded::Ready { model, .. } => (model.sections(), model.commits.len()),
                _ => panic!("the panel did not read the repository"),
            }
        };
        run(&["init", "--quiet"]);
        assert_eq!(sections(Scope::Current), (vec![Section::Changes], 0));
        run(&["commit", "--quiet", "--allow-empty", "-m", "first"]);
        run(&["checkout", "--quiet", "--orphan", "new"]);
        let both = vec![Section::Changes, Section::Commits];
        assert_eq!(sections(Scope::Current), (both.clone(), 0));
        assert_eq!(sections(Scope::All), (both, 1));
    }

    #[test]
    fn a_read_that_changes_nothing_still_gives_back_the_repository_a_change_of_trust_dropped() {
        let scratch = ide_core::testing::scratch("git-panel-trust");
        let root = scratch.join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let environment = vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOME".to_string(), scratch.to_string_lossy().into_owned()),
            ("GIT_CONFIG_GLOBAL".to_string(), "/dev/null".to_string()),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ];
        let made = std::process::Command::new("/usr/bin/git")
            .args(["init", "--quiet"])
            .current_dir(&root)
            .env_clear()
            .envs(environment.clone())
            .status()
            .unwrap();
        assert!(made.success());
        let git = Git::new(&ide_process::Supervisor::new(), environment);
        let mut state = crate::model::State::default();
        state.apply(read(
            &git,
            &root,
            Policy::Untrusted,
            StatusOptions::default(),
            TEN,
            &Since::nothing(),
        ));
        assert_eq!(state.phase, Phase::Ready);
        state.repo = None;
        assert!(!state.apply(read(
            &git,
            &root,
            Policy::Trusted,
            StatusOptions::default(),
            TEN,
            &Since::nothing()
        )));
        assert_eq!(
            state.repo.as_ref().map(ide_git::Repository::policy),
            Some(Policy::Trusted)
        );
    }
}
