//! What changes an order's worktree or the repository, each an operation a restart checks before it repeats it (E167).

use std::path::Path;

use ide_factory::effect::OperationEffect;
use ide_factory::event::{Action, OpResult, TargetState};
use ide_factory::ids::{BranchName, WorktreePath};
use ide_factory::{InputKind, OperationId, OrderId};

use crate::model::faults::Stopped;
use crate::owed::lost;
use crate::setups::Preparation;
use crate::space::measure_space;
use crate::{Leitstand, git};

/// The worktree of an order that goes, as the effect names it.
struct Leaving {
    path: WorktreePath,
    branch: BranchName,
    keep_branch: bool,
    reports: Vec<String>,
}

/// Runs what changes an order's worktree or the repository.
pub(super) struct Operations<'a>(pub(super) &'a Leitstand);

impl Operations<'_> {
    pub(super) fn run(&self, root: &Path, effect: OperationEffect) {
        match effect {
            OperationEffect::PrepareWorktree {
                order,
                op,
                branch,
                base,
                target,
                // The app keeps every worktree beside the project's data, wherever the workflow file asks for it.
                location: _,
                copy,
                setup,
            } => self.0.prepare(
                root,
                order,
                op,
                Preparation {
                    branch,
                    base,
                    target,
                    copy,
                    setup,
                },
            ),
            OperationEffect::Commit {
                order,
                op,
                message,
                parent,
                worktree,
            } => {
                let (id, branch) = (op.clone(), order.branch());
                let (folder, own) = (root.to_path_buf(), order.clone());
                self.operate(root, order, op, move |main| {
                    let copy = git::open_in(main, worktree.as_path());
                    match copy.and_then(|copy| Ok((copy, git::tree_of(&folder, &own)?))) {
                        Ok((copy, tree)) => git::commit_turn(&copy, tree.as_ref(), &branch, &id, &message, &parent),
                        Err(error) => git::failed(&error),
                    }
                });
            }
            OperationEffect::RejectHunks {
                order,
                op,
                hunks,
                base,
                worktree,
            } => self.operate(root, order, op, move |main| {
                let rejected =
                    git::open_in(main, worktree.as_path()).and_then(|copy| git::reject_hunks(&copy, &base, &hunks));
                match rejected {
                    Ok(()) => OpResult::Reversed,
                    Err(error) => git::failed(&error),
                }
            }),
            OperationEffect::MergeTarget { order, op, target } => {
                self.on_tree(root, order, op, move |main, tree| {
                    git::merge_target(main, tree, &target)
                });
            }
            OperationEffect::TakeOver {
                order,
                op,
                target,
                head,
                // The take-over looks for commits of the target the order lacks, whatever its head was before.
                expected: _,
            } => self.on_tree(root, order, op, move |main, tree| {
                git::take_over(main, tree, &head, &target)
            }),
            OperationEffect::RemoveCheckpoints { order, op, threads } => {
                let (folder, id) = (root.to_path_buf(), order.clone());
                self.operate(root, order, op, move |main| match git::tree_of(&folder, &id) {
                    Ok(tree) => git::remove_checkpoints(main, tree.map(|t| t.path).as_deref(), &threads),
                    Err(error) => git::failed(&error),
                });
            }
            OperationEffect::RemoveWorktree {
                order,
                op,
                path,
                branch,
                keep_branch,
                reports,
            } => self.remove_worktree(
                root,
                order,
                op,
                Leaving {
                    path,
                    branch,
                    keep_branch,
                    reports,
                },
            ),
            OperationEffect::Verify {
                order,
                op,
                action,
                target,
            } => self.verify(root, order, op, action, target),
        }
    }

    /// Runs `work` as the operation `op` in the worktree the app keeps for `order`.
    fn on_tree(
        &self,
        root: &Path,
        order: OrderId,
        op: OperationId,
        mut work: impl FnMut(&git::Repos, &ide_git::ThreadTree) -> OpResult + Send + 'static,
    ) {
        let (folder, id) = (root.to_path_buf(), order.clone());
        self.operate(root, order, op, move |main| match git::tree_of(&folder, &id) {
            Ok(Some(tree)) => work(main, &tree),
            Ok(None) => git::stopped(Stopped::NoWorktree),
            Err(error) => git::failed(&error),
        });
    }

    fn remove_worktree(&self, root: &Path, order: OrderId, op: OperationId, leaving: Leaving) {
        let desk = self.0.folders.desk(root, &order);
        self.0.folders.forget_refs(root, &order);
        let (folder, back, id) = (root.to_path_buf(), self.0.back(), order.clone());
        self.operate(root, order, op, move |main| {
            if let Some(desk) = &desk {
                desk.quiet();
            }
            let Leaving {
                path,
                branch,
                keep_branch,
                reports,
            } = &leaving;
            // The copies are only for convenience: what an accepted order wrote is in its commits.
            if let Err(error) = ide_factory::reports::keep(path.as_path(), &folder, &id, reports) {
                ide_core::diag::report("keeping an order's reports", error);
            }
            let result = git::remove_worktree(main, &folder, &id, path, branch, *keep_branch);
            measure_space(&back, &folder);
            result
        });
    }

    /// Whether the operation `op` begun before a restart reached `target`, as the repository or the service tells.
    fn verify(&self, root: &Path, order: OrderId, op: OperationId, action: Action, target: TargetState) {
        // A preparation still in flight answers for itself when it ends.
        if self.0.folders.setup_runs(root, &order, &op) {
            return;
        }
        if target.on_service() {
            return self.0.bridge.verify_on_service(root, order, op, target);
        }
        let folder = root.to_path_buf();
        self.0.bridge.on_git(root, lost(&order, &op), move |main, _| {
            let (order, op) = (order.clone(), op.clone());
            match main.and_then(|main| git::verify(&main, &folder, &order, &action, &target)) {
                Ok(reached) => InputKind::Verified { order, op, reached },
                Err(error) => InputKind::Done {
                    order,
                    op,
                    result: git::failed(&error),
                },
            }
        });
    }

    /// Runs the operation `op` of `order` on the lane of its repository. Before it is tried again it is checked whether
    /// the try before reached its target after all, as after a restart, so nothing happens twice.
    fn operate(
        &self,
        root: &Path,
        order: OrderId,
        op: OperationId,
        mut work: impl FnMut(&git::Repos) -> OpResult + Send + 'static,
    ) {
        let begun = self
            .0
            .with_order(root, &order, |o| o.work().open_operation(&op).cloned());
        // The folder can be gone while the branch is not, and removing both again does no harm.
        let checked = begun.flatten().filter(|a| !matches!(a, Action::RemoveWorktree { .. }));
        let folder = root.to_path_buf();
        self.0.bridge.on_git(root, lost(&order, &op), move |main, again| {
            let reached = |main: &git::Repos| match checked.as_ref().filter(|_| again) {
                Some(action) => git::verify(main, &folder, &order, action, &action.target(&op)),
                None => Ok(None),
            };
            let result = match main.and_then(|main| Ok((reached(&main)?, main))) {
                Ok((Some(reached), _)) => reached,
                Ok((None, main)) => work(&main),
                Err(error) => git::failed(&error),
            };
            InputKind::Done {
                order: order.clone(),
                op: op.clone(),
                result,
            }
        });
    }
}
