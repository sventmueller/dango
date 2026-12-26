//! The orchestrator's git (E192): every call through `Git::unattended`, without the repository's hooks,
//! with the login shell's environment stripped of credentials (E186) and a deadline; worktrees made, merged, taken over and removed through
//! `ide_git::thread_trees::order`; and the checks a restart makes before it repeats a side effect. Everything here
//! blocks and runs on the lane of its repository.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ide_factory::effect::ScanRange;
use ide_factory::event::{Action, OpResult, TargetState};
use ide_factory::gates::SecretScan;
use ide_factory::ids::{BranchName, CheckpointThreadName, CommitHash, TreeHash, WorktreePath};
use ide_factory::input::{RefChange, ReviewInput};
use ide_factory::relevance::{Change, ChangeKind};
use ide_factory::{OPERATION_TRAILER, OperationId, OrderId, TakeOverBlocker};
use ide_git::thread_trees::{self, order};
use ide_git::{CheckpointThread, Checkpoints, CommitId, CommitOptions, Git, Repository, ThreadTree};
use ide_process::Supervisor;

use super::not_run::ToFault;
use crate::model::faults::Stopped;

/// How long one effect's git calls may take altogether.
const DEADLINE: Duration = Duration::from_secs(10 * 60);

/// The user's repository as the orchestrator's git sees it, with that git for its other folders.
pub(super) struct Repos {
    pub(super) git: Git,
    pub(super) main: Repository,
}

impl std::ops::Deref for Repos {
    type Target = Repository;

    fn deref(&self) -> &Repository {
        &self.main
    }
}

/// The orchestrator's git for the folder at `root`, from the login shell's environment `login`.
pub(super) fn open(root: &Path, login: &[(String, String)]) -> ide_git::Result<Repos> {
    let env = ide_process::order_env::for_orders(login, &[]);
    let git = Git::new(Supervisor::global(), login.to_vec())
        .unattended(env, Instant::now() + DEADLINE)
        .bound_to(root);
    let main = git.discover(root, ide_git::Policy::Trusted)?;
    Ok(Repos { git, main })
}

/// The same git in another folder of the repository, such as an order's worktree.
pub(super) fn open_in(repos: &Repos, folder: &Path) -> ide_git::Result<Repository> {
    repos.git.discover(folder, ide_git::Policy::Trusted)
}

pub(super) fn failed(error: &impl ToFault) -> OpResult {
    OpResult::Failed {
        fault: error.to_fault(),
    }
}

pub(super) fn stopped(by: Stopped) -> OpResult {
    OpResult::Failed { fault: by.fault() }
}

/// The order's worktree as the app keeps it beside the folder of worktrees.
pub(super) fn tree_of(root: &Path, order: &OrderId) -> ide_git::Result<Option<ThreadTree>> {
    Ok(thread_trees::listed(root)?
        .into_iter()
        .find(|tree| tree.order.as_deref() == Some(order.0.as_str())))
}

fn tree(repo: &Repository, branch: &BranchName) -> ide_git::Result<Option<TreeHash>> {
    Ok(repo.branch_head(branch.as_str())?.map(|head| TreeHash::new(head.tree)))
}

/// `commit` in the factory's terms.
pub(super) fn hash(commit: &CommitId) -> CommitHash {
    CommitHash::new(commit.as_str())
}

/// The tip of `branch`, `None` where there is none.
fn tip(repo: &Repository, branch: &BranchName) -> ide_git::Result<Option<CommitId>> {
    repo.resolve(&format!("refs/heads/{branch}"))
}

/// `path` as the factory names an order's worktree.
pub(super) fn worktree_path(path: &Path) -> WorktreePath {
    WorktreePath::new(path.to_string_lossy())
}

/// The branch name below `refs/heads/`.
fn short(branch: &str) -> &str {
    branch.strip_prefix("refs/heads/").unwrap_or(branch)
}

/// Makes the order's worktree on `branch` at `base`, a commit of `target`, or finds the one a run before made.
pub(super) fn make_worktree(
    main: &Repos,
    root: &Path,
    order: &OrderId,
    branch: &BranchName,
    base: &CommitHash,
    target: &BranchName,
) -> Result<ThreadTree, Box<OpResult>> {
    let known = tree_of(root, order).map_err(|error| Box::new(failed(&error)))?;
    if let Some(tree) = known.filter(|t| t.branch == branch.as_str() && t.path.is_dir()) {
        start_at(main, &tree, base)?;
        return Ok(tree);
    }
    let made = order::create(main, root, &order.0, "", &order.0, Some(target.as_str())).map_err(|error| {
        Box::new(match error {
            thread_trees::TreeError::Git(error) => failed(&error),
            thread_trees::TreeError::Io(error) => failed(&error),
            thread_trees::TreeError::NoCommit | thread_trees::TreeError::NoBranch(_) => {
                stopped(Stopped::NoBranch(target.to_string()))
            }
        })
    })?;
    if made.branch != branch.as_str() {
        return Err(Box::new(stopped(Stopped::BranchTaken(branch.to_string()))));
    }
    exclude_from_backup(&made.path);
    start_at(main, &made, base)?;
    Ok(made)
}

/// Puts the untouched worktree `tree` at `base`, where its order starts: a worktree is made at the tip of the target
/// branch, which can have moved on while the order waited for its turn.
fn start_at(main: &Repos, tree: &ThreadTree, base: &CommitHash) -> Result<(), Box<OpResult>> {
    let moved = || -> ide_git::Result<bool> {
        let copy = open_in(main, &tree.path)?;
        let head = copy.head()?;
        if head.as_ref().map(CommitId::as_str) == Some(base.as_str()) {
            return Ok(true);
        }
        // A commit on top of where it was made is work, which a reset would drop.
        if head.as_ref() != Some(&tree.base) {
            return Ok(false);
        }
        copy.destructive().reset_hard(base.as_str())?;
        Ok(true)
    };
    match moved() {
        Ok(true) => Ok(()),
        Ok(false) => Err(Box::new(stopped(Stopped::OtherCommit))),
        Err(error) => Err(Box::new(failed(&error))),
    }
}

/// Keeps Time Machine away from a worktree, whose build folder can take gigabytes.
#[cfg(target_vendor = "apple")]
fn exclude_from_backup(folder: &Path) {
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSNumber, NSString, NSURL, NSURLIsExcludedFromBackupKey};
    let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&folder.to_string_lossy()), true);
    let yes = NSNumber::new_bool(true);
    let value: &AnyObject = &yes;
    // SAFETY: The key is the framework's own constant, which lives as long as the process, and it takes a boolean
    // NSNumber as its value.
    let set = unsafe { url.setResourceValue_forKey_error(Some(value), NSURLIsExcludedFromBackupKey) };
    if let Err(error) = set {
        ide_core::diag::report("excluding a worktree from backups", error.localizedDescription());
    }
}

/// Linux has no common flag for backups to honour.
#[cfg(not(target_vendor = "apple"))]
fn exclude_from_backup(_folder: &Path) {}

/// The commit the worktree `tree` was made at where that lies after `parent`, the commit its order froze: an older
/// version made worktrees at the tip of the target branch, which had moved on.
fn made_later(repo: &Repository, tree: &ThreadTree, parent: &CommitHash) -> ide_git::Result<Option<CommitHash>> {
    let made_at = hash(&tree.base);
    if made_at == *parent {
        return Ok(None);
    }
    let shared = repo.merge_base(parent.as_str(), made_at.as_str())?;
    Ok(shared
        .is_some_and(|shared| shared.as_str() == parent.as_str())
        .then_some(made_at))
}

/// [`made_later`] where `head` stands on that commit, which is the order's base then.
fn later_base(
    repo: &Repository,
    tree: Option<&ThreadTree>,
    parent: &CommitHash,
    head: &CommitHash,
) -> ide_git::Result<Option<CommitHash>> {
    let later = match tree {
        Some(tree) => made_later(repo, tree, parent)?,
        None => None,
    };
    match later {
        Some(later) if descends(repo, &later, head)? => Ok(Some(later)),
        _ => Ok(None),
    }
}

/// Whether `head` is `from` or stands on it.
fn descends(repo: &Repository, from: &CommitHash, head: &CommitHash) -> ide_git::Result<bool> {
    let shared = repo.merge_base(from.as_str(), head.as_str())?;
    Ok(shared.is_some_and(|shared| shared.as_str() == from.as_str()))
}

/// [`commit`] for an order's worktree `tree`: one that was made after `parent` commits on where it was made, and the
/// result names that commit as the order's base.
pub(super) fn commit_turn(
    copy: &Repository,
    tree: Option<&ThreadTree>,
    branch: &BranchName,
    op: &OperationId,
    message: &str,
    parent: &CommitHash,
) -> OpResult {
    let later = || -> ide_git::Result<Option<CommitHash>> {
        let tree = tree.filter(|tree| tree.branch == branch.as_str());
        match copy.head()? {
            Some(head) => later_base(copy, tree, parent, &hash(&head)),
            None => Ok(None),
        }
    };
    let later = match later() {
        Ok(later) => later,
        Err(error) => return failed(&error),
    };
    match commit(copy, branch, op, message, later.as_ref().unwrap_or(parent)) {
        OpResult::Committed { commit, tree, .. } => OpResult::Committed {
            commit,
            tree,
            base: later,
        },
        other => other,
    }
}

/// Whether the worktree is on `branch` with its head `head` on top of `parent`, as after commits of the user or the
/// agent.
fn on_top(copy: &Repository, branch: &BranchName, parent: &CommitHash, head: &CommitHash) -> ide_git::Result<bool> {
    Ok(copy.current_branch()?.as_deref() == Some(branch.as_str()) && descends(copy, parent, head)?)
}

/// Commits what the worktree holds with `message` and the operation in its trailer, without hooks, if its head is
/// `parent` or the order's branch went on from there; commits made meanwhile become part of the order.
pub(super) fn commit(
    copy: &Repository,
    branch: &BranchName,
    op: &OperationId,
    message: &str,
    parent: &CommitHash,
) -> OpResult {
    let head = match copy.head() {
        Ok(Some(head)) => hash(&head),
        Ok(None) => return stopped(Stopped::OtherCommit),
        Err(error) => return failed(&error),
    };
    let went_on = head != *parent;
    if went_on {
        match on_top(copy, branch, parent, &head) {
            Ok(true) => {}
            Ok(false) => return stopped(Stopped::OtherCommit),
            Err(error) => return failed(&error),
        }
    }
    if let Err(error) = copy.stage_all() {
        return failed(&error);
    }
    let message = format!("{}\n\n{OPERATION_TRAILER}: {op}\n", message.trim_end());
    let commit = match copy.commit(&message, CommitOptions::default()) {
        Ok(commit) => hash(&commit),
        Err(ide_git::Error::NothingToCommit) if went_on => head,
        Err(ide_git::Error::NothingToCommit) => return OpResult::NothingToCommit,
        Err(error) => return failed(&error),
    };
    match tree(copy, branch) {
        Ok(Some(tree)) => OpResult::Committed {
            commit,
            tree,
            base: None,
        },
        Ok(None) => stopped(Stopped::NoBranch(branch.to_string())),
        Err(error) => failed(&error),
    }
}

/// The paths the diff from `base` to `head` changes, as the factory classifies them.
pub(super) fn diff_names(repo: &Repository, base: &CommitHash, head: &CommitHash) -> ide_git::Result<Vec<Change>> {
    let files = repo.changes_between(base.as_str(), head.as_str())?;
    files
        .into_iter()
        .map(|file| {
            let path = file.path.to_string_lossy().into_owned();
            // Where a file comes from decides whether it was a protected one, so a diff that leaves it out is no answer.
            let from = || match &file.from {
                Some(from) => Ok(from.to_string_lossy().into_owned()),
                None => Err(ide_git::Error::Unexpected {
                    what: format!("git names no file {path} was made of"),
                }),
            };
            let kind = match file.change {
                ide_git::Change::Added => ChangeKind::Added,
                ide_git::Change::Deleted => ChangeKind::Deleted,
                ide_git::Change::Modified | ide_git::Change::Unmerged => ChangeKind::Modified,
                ide_git::Change::Renamed { .. } => ChangeKind::Renamed(from()?),
                ide_git::Change::Copied { .. } => ChangeKind::Copied(from()?),
            };
            Ok(Change::new(&path, kind))
        })
        .collect()
}

/// The added lines of the worktree's changes since `since`, binary files included, as one text for gitleaks, with
/// where each line is.
fn added_text(copy: &Repository, since: &str) -> ide_git::Result<(String, Vec<String>)> {
    let mut text = String::new();
    let mut places = Vec::new();
    for file in copy.diff_since_as_text(since)? {
        let path = file.path().to_string_lossy().into_owned();
        for line in file.hunks.iter().flat_map(|h| &h.lines) {
            if line.kind == ide_git::LineKind::Added {
                let place = format!("{path}:{}", line.new_number.unwrap_or_default());
                for scanned in scanned_lines(&line.content) {
                    text.push_str(&scanned);
                    text.push('\n');
                    places.push(place.clone());
                }
            }
        }
    }
    Ok((text, places))
}

/// What gitleaks reads of one added line: the line itself, and for one with NUL bytes, as UTF-16 text and binary
/// files have, also the line without them and each piece between them, so a token in UTF-16 or among binary data is
/// read whole.
fn scanned_lines(content: &[u8]) -> Vec<String> {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(['\r', '\0'], " ");
    if !content.contains(&0) {
        return vec![text(content)];
    }
    let without: Vec<u8> = content.iter().copied().filter(|&byte| byte != 0).collect();
    let mut lines = vec![text(&without)];
    lines.extend(
        content
            .split(|&byte| byte == 0)
            .filter(|piece| !piece.is_empty())
            .map(text),
    );
    lines
}

/// `range` for the worktree of `order`: what one made after the commit its order froze holds from before is not the
/// order's.
pub(super) fn own_range(main: &Repos, root: &Path, order: &OrderId, range: &ScanRange) -> ide_git::Result<ScanRange> {
    let ScanRange::Pending { head } = range else {
        return Ok(range.clone());
    };
    let later = match tree_of(root, order)? {
        Some(tree) => made_later(main, &tree, head)?,
        None => None,
    };
    Ok(ScanRange::Pending {
        head: later.unwrap_or_else(|| head.clone()),
    })
}

/// The secrets scan of the worktree's changes in `range` with the rules frozen from the main checkout.
pub(super) fn scan(
    repos: &Repos,
    worktree: &Path,
    range: &ScanRange,
    rules: &ide_git::FrozenRules,
) -> ide_git::Result<SecretScan> {
    let copy = open_in(repos, worktree)?;
    let since = match range {
        ScanRange::Pending { head } => head.as_str(),
        ScanRange::Diff { base, .. } => base.as_str(),
    };
    let (text, places) = added_text(&copy, since)?;
    if text.is_empty() {
        return Ok(SecretScan::Clean);
    }
    Ok(match repos.git.scan_text_frozen(&text, rules)? {
        ide_git::SecretScan::NotInstalled => SecretScan::NotInstalled,
        ide_git::SecretScan::Clean => SecretScan::Clean,
        ide_git::SecretScan::Found(findings) => SecretScan::Found {
            count: u32::try_from(findings.len()).unwrap_or(u32::MAX),
            places: findings
                .iter()
                .map(|f| {
                    let index = usize::try_from(f.line).unwrap_or(1).saturating_sub(1);
                    places.get(index).cloned().unwrap_or_else(|| format!("{}", f.line))
                })
                .collect(),
        },
    })
}

/// `tree` with the branch the order's log says it is taken over into, whatever the app kept beside the worktree.
fn into_target(tree: &ThreadTree, target: &BranchName) -> ThreadTree {
    ThreadTree {
        base_branch: Some(target.to_string()),
        ..tree.clone()
    }
}

/// Merges `target` into the order's branch in the worktree; on conflict the merge is undone.
pub(super) fn merge_target(main: &Repos, tree: &ThreadTree, target: &BranchName) -> OpResult {
    let tree = &into_target(tree, target);
    let copy = match open_in(main, &tree.path) {
        Ok(copy) => copy,
        Err(error) => return failed(&error),
    };
    match order::merge_base(&copy, tree) {
        Ok(merged) => {
            let moved = matches!(merged, order::BaseMerge::Merged(_));
            if let order::BaseMerge::Conflicts(paths) = merged {
                if let Err(error) = copy.destructive().abort_operation() {
                    return failed(&error);
                }
                return OpResult::Conflict {
                    paths: paths.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
                };
            }
            let (head, base_tip) = match (copy.head(), tip(&copy, target)) {
                (Ok(Some(head)), Ok(Some(base_tip))) => (head, base_tip),
                (Err(error), _) | (_, Err(error)) => return failed(&error),
                _ => {
                    return stopped(Stopped::NoBranch(target.to_string()));
                }
            };
            match tree_of_commit(&copy, &BranchName::new(tree.branch.as_str())) {
                Ok(tree) => OpResult::Merged {
                    head: hash(&head),
                    tree,
                    base: hash(&base_tip),
                    moved,
                },
                Err(error) => failed(&error),
            }
        }
        Err(error) => failed(&error),
    }
}

pub(super) fn tree_of_commit(repo: &Repository, branch: &BranchName) -> ide_git::Result<TreeHash> {
    tree(repo, branch)?.ok_or_else(|| ide_git::Error::Unexpected {
        what: format!("{branch} has no commit"),
    })
}

/// Takes the order over into `target` in the user's working copy.
pub(super) fn take_over(main: &Repository, tree: &ThreadTree, head: &CommitHash, target: &BranchName) -> OpResult {
    let Some(accepted) = CommitId::parse(head.as_str()) else {
        return stopped(Stopped::NotACommit);
    };
    match order::take_over(main, &into_target(tree, target), &accepted) {
        Ok(commit) => OpResult::TakenOver { commit: hash(&commit) },
        Err(order::TakeOverError::Refused(refusal)) => match refusal {
            order::Refusal::OtherBranch { current, .. } => OpResult::Blocked {
                blocker: TakeOverBlocker::OtherBranch(current.map(BranchName::new)),
            },
            order::Refusal::NotClean { .. } | order::Refusal::InOperation(_) => OpResult::Blocked {
                blocker: TakeOverBlocker::Dirty,
            },
            order::Refusal::BaseAhead { .. } => OpResult::TargetMoved,
            order::Refusal::NoBase | order::Refusal::Moved { .. } => stopped(Stopped::BranchMoved),
        },
        Err(order::TakeOverError::Git(error)) => failed(&error),
    }
}

fn threads(names: &[CheckpointThreadName]) -> ide_git::Result<Vec<CheckpointThread>> {
    names.iter().map(|name| CheckpointThread::new(name.as_str())).collect()
}

/// The worktree at `path` for its checkpoints, while it is there; without it they go through the main repository, which
/// holds their refs too.
fn checkpointed(main: &Repos, path: Option<&Path>) -> Option<Repository> {
    match open_in(main, path.filter(|path| path.is_dir())?) {
        Ok(copy) => Some(copy),
        Err(error) => {
            ide_core::diag::report("opening an order's worktree for its checkpoints", error);
            None
        }
    }
}

/// Removes the order's checkpoints, through the worktree while it is there, else through the main repository.
pub(super) fn remove_checkpoints(main: &Repos, worktree: Option<&Path>, names: &[CheckpointThreadName]) -> OpResult {
    let copy = checkpointed(main, worktree);
    let checkpoints = Checkpoints::for_repository(copy.as_ref().unwrap_or(&main.main));
    let removed = threads(names).and_then(|threads| {
        threads
            .iter()
            .try_for_each(|thread| checkpoints.delete_thread(thread).map(drop))
    });
    match removed {
        Ok(()) => OpResult::Removed,
        Err(error) => failed(&error),
    }
}

/// Removes the order's worktree and, unless `keep_branch`, its branch.
pub(super) fn remove_worktree(
    main: &Repository,
    root: &Path,
    order: &OrderId,
    path: &WorktreePath,
    branch: &BranchName,
    keep_branch: bool,
) -> OpResult {
    match remove_tree(main, root, order, path, branch, keep_branch) {
        Ok(()) => OpResult::Removed,
        Err(error) => failed(&error),
    }
}

fn remove_tree(
    main: &Repository,
    root: &Path,
    order: &OrderId,
    path: &WorktreePath,
    branch: &BranchName,
    keep_branch: bool,
) -> ide_git::Result<()> {
    let tree = match tree_of(root, order)? {
        Some(tree) => tree,
        None => {
            // Without a path, a stopped preparation may have left a worktree that nothing but its branch names.
            let path = if path.as_str().is_empty() {
                let full = format!("refs/heads/{branch}");
                let left = main.worktrees()?.into_iter().find(|w| w.branch.as_ref() == Some(&full));
                let Some(left) = left.filter(|w| !w.main) else {
                    return Ok(());
                };
                left.path
            } else {
                path.as_path().to_path_buf()
            };
            ThreadTree {
                path,
                branch: branch.to_string(),
                title: order.0.clone(),
                base: unreachable_commit(),
                base_branch: None,
                agent: String::new(),
                order: Some(order.0.clone()),
            }
        }
    };
    order::remove(main, &tree, &[], !keep_branch).map(drop)
}

/// A commit id no repository has; only for a worktree record rebuilt to remove it.
#[expect(clippy::expect_used, reason = "forty zeros are a well-formed commit id")]
fn unreachable_commit() -> CommitId {
    CommitId::parse(&"0".repeat(40)).expect("forty zeros name a commit")
}

/// Whether the target state of an operation holds, with what it achieved if so.
pub(super) fn verify(
    main: &Repos,
    root: &Path,
    order: &OrderId,
    action: &Action,
    target: &TargetState,
) -> ide_git::Result<Option<OpResult>> {
    Ok(match target {
        TargetState::WorktreeReady { branch } => worktree_ready(main, root, order, branch)?,
        TargetState::HunksReversed { head, hunks } => hunks_reversed(main, root, order, head, hunks)?,
        TargetState::CommitWithTrailer {
            branch,
            parent,
            operation,
        } => {
            let trailer = format!("{OPERATION_TRAILER}: {operation}");
            let made = main
                .branch_head(branch.as_str())?
                .filter(|head| head.message.lines().any(|line| line.trim() == trailer));
            let Some(head) = made else { return Ok(None) };
            let commit = hash(&head.commit);
            if !descends(main, parent, &commit)? {
                return Ok(None);
            }
            let base = later_base(main, tree_of(root, order)?.as_ref(), parent, &commit)?;
            Some(OpResult::Committed {
                commit,
                tree: TreeHash::new(head.tree),
                base,
            })
        }
        TargetState::BranchContains { branch, other } => {
            let Some(tip) = tip(main, branch)? else {
                return Ok(None);
            };
            let Some(other_commit) = main.resolve(other.as_str())? else {
                return Ok(None);
            };
            if main.merge_base(tip.as_str(), other_commit.as_str())?.as_ref() != Some(&other_commit) {
                return Ok(None);
            }
            Some(match action {
                Action::TakeOver { .. } => OpResult::TakenOver { commit: hash(&tip) },
                _ => OpResult::Merged {
                    head: hash(&tip),
                    tree: tree_of_commit(main, branch)?,
                    base: hash(&other_commit),
                    moved: true,
                },
            })
        }
        TargetState::CheckpointsGone { threads: names } => {
            let tree = tree_of(root, order)?;
            let copy = checkpointed(main, tree.as_ref().map(|tree| tree.path.as_path()));
            let checkpoints = Checkpoints::for_repository(copy.as_ref().unwrap_or(&main.main));
            let mut left = 0;
            for thread in threads(names)? {
                left += checkpoints.list(Some(&thread))?.len();
            }
            (left == 0).then_some(OpResult::Removed)
        }
        // The worktree of a stopped preparation has no known path, so its removal is made again.
        TargetState::WorktreeGone { path } if path.as_str().is_empty() => None,
        TargetState::WorktreeGone { path } => (!path.as_path().try_exists()?).then_some(OpResult::Removed),
        TargetState::RemoteBranchAt { .. } | TargetState::ChangeFor { .. } | TargetState::IssueComment { .. } => {
            return Err(ide_git::Error::Unexpected {
                what: "the service, not the repository, tells whether a step of publishing happened".into(),
            });
        }
    })
}

/// Where a prepared worktree keeps its mark: in its administrative folder in the main repository, which goes with the
/// worktree, so a worktree made again never finds the mark of an earlier one.
fn prepared_mark(main: &Repos, worktree: &Path) -> ide_git::Result<PathBuf> {
    Ok(open_in(main, worktree)?.git_dir().join("order-prepared.json"))
}

/// Marks the worktree at `worktree` as prepared with `prepared`, once its files are copied and its setup ran, for the
/// check after a restart.
pub(super) fn mark_prepared(main: &Repos, worktree: &Path, prepared: &OpResult) -> ide_git::Result<()> {
    let mark = prepared_mark(main, worktree)?;
    let json = serde_json::to_vec(prepared).map_err(std::io::Error::other)?;
    super::store::write_atomically(&mark, &json)?;
    Ok(())
}

/// The order's worktree on `branch` as its preparation left it, if it finished; a worktree without the mark was cut
/// off before its files were copied or its setup ran, and is removed so it is prepared again.
fn worktree_ready(
    main: &Repos,
    root: &Path,
    order: &OrderId,
    branch: &BranchName,
) -> ide_git::Result<Option<OpResult>> {
    let on = main
        .worktrees()?
        .into_iter()
        .find(|w| w.branch.as_deref().map(short) == Some(branch.as_str()));
    let Some(worktree) = on else { return Ok(None) };
    let path = worktree_path(&worktree.path);
    match mark(&prepared_mark(main, &worktree.path)?)? {
        Some(OpResult::Prepared { setup, copied, .. }) => Ok(Some(OpResult::Prepared {
            path,
            tree: tree_of_commit(main, branch)?,
            setup,
            copied,
        })),
        Some(_) => Err(ide_git::Error::Unexpected {
            what: "the mark of a prepared worktree tells of something else".into(),
        }),
        None => {
            remove_tree(main, root, order, &path, branch, false)?;
            Ok(None)
        }
    }
}

/// The mark at `path`; `None` only for one that is not there or was cut off, which tells of a preparation that did not
/// finish and lets its worktree go.
fn mark(path: &Path) -> ide_git::Result<Option<OpResult>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    match serde_json::from_slice(&bytes) {
        Ok(mark) => Ok(Some(mark)),
        Err(error) if error.is_eof() => Ok(None),
        Err(error) => Err(ide_git::Error::Unexpected {
            what: format!("the mark of a prepared worktree does not read: {error}"),
        }),
    }
}

/// Whether the order's worktree at `head` has the rejected hunks reversed in every file they touch; a reversal cut
/// off part way is undone, since doing it again counts the hunks anew.
fn hunks_reversed(
    main: &Repos,
    root: &Path,
    order: &OrderId,
    head: &CommitHash,
    hunks: &[ide_factory::HunkId],
) -> ide_git::Result<Option<OpResult>> {
    let Some(tree) = tree_of(root, order)?.filter(|t| t.path.is_dir()) else {
        return Ok(None);
    };
    let copy = open_in(main, &tree.path)?;
    if copy.head()?.as_ref().map(hash).as_ref() != Some(head) {
        return Err(ide_git::Error::Unexpected {
            what: format!("the worktree of {order} is no longer at {head}"),
        });
    }
    let mut paths: Vec<PathBuf> = hunks
        .iter()
        .map(|hunk| match hunk.0.rsplit_once('#') {
            Some((path, _)) => Ok(PathBuf::from(path)),
            None => Err(ide_git::Error::Unexpected {
                what: format!("the rejected hunk {} names no file", hunk.0),
            }),
        })
        .collect::<ide_git::Result<_>>()?;
    paths.sort();
    paths.dedup();
    let mut changed = 0;
    for path in &paths {
        if !copy.diff_since(head.as_str(), std::slice::from_ref(path))?.is_empty() {
            changed += 1;
        }
    }
    if changed == paths.len() {
        return Ok(Some(OpResult::Reversed));
    }
    copy.discard(&paths)?;
    Ok(None)
}

/// The diff of the order and the messages of its commits since `base`, for the reviewer.
pub(super) fn review_input(copy: &Repository, base: &CommitHash, head: &CommitHash) -> ide_git::Result<ReviewInput> {
    let diff = String::from_utf8_lossy(&copy.full_diff(base.as_str(), head.as_str())?).into_owned();
    let mut messages = Vec::new();
    for commit in copy.history(200, None)? {
        if commit.hash.as_str() == base.as_str() {
            break;
        }
        let body = commit
            .body
            .lines()
            .filter(|l| !l.starts_with(OPERATION_TRAILER))
            .collect::<Vec<_>>()
            .join("\n");
        messages.push(format!("{}\n{}", commit.subject, body).trim_end().to_string());
    }
    Ok(ReviewInput {
        diff,
        commits: messages.join("\n\n"),
    })
}

/// The commits an order's diff lies between.
pub(super) struct Span {
    pub(super) base: CommitHash,
    pub(super) head: CommitHash,
}

/// Whether the order's diff against the new base is byte for byte the one against the old.
pub(super) fn same_diff(repo: &Repository, old: &Span, new: &Span) -> ide_git::Result<bool> {
    let diff = |span: &Span| repo.full_diff(span.base.as_str(), span.head.as_str());
    Ok(diff(old)? == diff(new)?)
}

/// The name of `hunk` of the file `path` for partial acceptance: the file and a hash of the hunk's place and lines, so
/// a name never fits another change.
pub(super) fn hunk_id(path: &str, hunk: &ide_git::Hunk) -> ide_factory::HunkId {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let place = [hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count];
    hasher.update(format!("{place:?}"));
    for line in &hunk.lines {
        hasher.update(match line.kind {
            ide_git::LineKind::Context => b" ",
            ide_git::LineKind::Added => b"+",
            ide_git::LineKind::Removed => b"-",
        });
        hasher.update(&line.content);
        hasher.update(if line.missing_newline { b"\\" } else { b"\n" });
    }
    let hash: String = hasher.finalize()[..16].iter().map(|b| format!("{b:02x}")).collect();
    ide_factory::HunkId(format!("{path}#{hash}"))
}

/// Reverses the hunks the user rejected at G2 in the worktree, each named by [`hunk_id`] in the diff of the order since
/// `base`. When one of them is no longer in that diff, nothing is reversed, since the user chose from another diff.
pub(super) fn reject_hunks(copy: &Repository, base: &CommitHash, hunks: &[ide_factory::HunkId]) -> ide_git::Result<()> {
    let diffs = copy.diff_since(base.as_str(), &[] as &[PathBuf])?;
    let mut named: BTreeMap<ide_factory::HunkId, (usize, usize)> = BTreeMap::new();
    for (file, diff) in diffs.iter().enumerate() {
        let path = diff.path().to_string_lossy();
        for (index, hunk) in diff.hunks.iter().enumerate() {
            named.entry(hunk_id(&path, hunk)).or_insert((file, index));
        }
    }
    let mut chosen: Vec<(&ide_git::FileDiff, Vec<usize>)> = Vec::new();
    let mut missing: Vec<&str> = Vec::new();
    for wanted in hunks {
        match named.get(wanted) {
            Some(&(file, index)) => {
                let diff = &diffs[file];
                match chosen.iter_mut().find(|(d, _)| std::ptr::eq(*d, diff)) {
                    Some((_, indices)) => indices.push(index),
                    None => chosen.push((diff, vec![index])),
                }
            }
            None => missing.push(&wanted.0),
        }
    }
    if !missing.is_empty() {
        return Err(ide_git::Error::PatchDoesNotApply {
            output: format!("not in the order's diff any more: {}", missing.join(", ")),
        });
    }
    for (diff, indices) in chosen {
        // A new file whose every hunk goes is removed: the builder's state stays in the order's commits.
        if diff.change == ide_git::Change::Added && indices.len() == diff.hunks.len() {
            ide_factory::order_files::remove_file(&copy.root().join(diff.path())).map_err(|error| {
                ide_git::Error::Unexpected {
                    what: format!("removing {}: {error}", diff.path().display()),
                }
            })?;
            continue;
        }
        copy.discard_hunks(diff, &indices)?;
    }
    Ok(())
}

pub(super) fn refs(main: &Repository) -> ide_git::Result<ide_git::RefSnapshot> {
    main.ref_snapshot()
}

/// What changed between two snapshots, with what Dango made itself marked: checkpoints of every session, and the
/// branches of other orders.
pub(super) fn ref_changes(
    before: &ide_git::RefSnapshot,
    after: &ide_git::RefSnapshot,
    own_branch: &BranchName,
) -> Vec<RefChange> {
    let own = format!("refs/heads/{own_branch}");
    before
        .changes_to(after)
        .all()
        .map(|change| RefChange {
            name: change.name.clone(),
            before: change.before.clone().map(CommitHash::new),
            after: change.after.clone().map(CommitHash::new),
            by_dango: change.kind == ide_git::RefKind::Checkpoint
                || (change.name.starts_with("refs/heads/order/") && change.name != own),
        })
        .collect()
}

#[cfg(test)]
#[path = "git_tests.rs"]
mod tests;
