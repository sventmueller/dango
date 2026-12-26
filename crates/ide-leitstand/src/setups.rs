//! The preparations of order worktrees in flight, with what stops their setup command (E188, C67): an abort, a pause
//! (but the Mac's sleep, which suspends the command with everything else), the folder's last window closing and
//! quitting stop it. A stopped preparation reaches its factory as an operation whose target was not reached, so
//! resuming prepares the worktree again and runs the setup command anew.

use std::path::{Path, PathBuf};

use ide_core::Cancel;
use ide_factory::effect::SandboxRun;
use ide_factory::event::OpResult;
use ide_factory::evidence::{Manifest, ManifestEntry};
use ide_factory::ids::{BranchName, CommitHash, FrozenDir};
use ide_factory::{Condition, InputKind, OperationId, Order, OrderId, PauseReason};

use super::delivery::{Delivery, RepositoryNews};
use super::environment::login;
use super::job::{Job, Place};
use super::owed::Owed;
use super::space::measure_space;
use super::state::Folders;
use super::{Leitstand, freeze, gates, git, manifest, retry, siblings, threads};
use crate::Host;

/// The worktree an order asked for.
pub(super) struct Preparation {
    pub(super) branch: BranchName,
    /// The commit it starts at.
    pub(super) base: CommitHash,
    /// The branch the order is taken over into.
    pub(super) target: BranchName,
    /// The files to copy from the working copy.
    pub(super) copy: Vec<String>,
    pub(super) setup: Option<SandboxRun>,
}

/// What a preparation that ended tells its factory: what it achieved, or nothing when it was stopped.
pub(super) fn ended(order: OrderId, op: OperationId, result: OpResult, cancel: &Cancel) -> InputKind {
    if cancel.is_cancelled() {
        InputKind::Verified {
            order,
            op,
            reached: None,
        }
    } else {
        InputKind::Done { order, op, result }
    }
}

/// Whether the preparation of `order` stops, as the order no longer runs.
fn stops(order: Option<&Order>) -> bool {
    order.is_none_or(|o| o.finished() || !keeps_running(o.condition()))
}

fn keeps_running(condition: &Condition) -> bool {
    matches!(condition, Condition::Running | Condition::Paused(PauseReason::Sleep))
}

impl Leitstand {
    /// Makes the order's worktree, copies the listed files from the working copy and runs the setup command.
    pub(super) fn prepare(&self, root: &Path, order: OrderId, op: OperationId, wanted: Preparation) {
        let Some(frozen) = self.with_order(root, &order, |o| o.work().frozen().cloned()) else {
            return;
        };
        let run_folder = self.folders.next_run(root, &order);
        let cancel = self.folders.setup_started(root, &order, &op);
        let folder = root.to_path_buf();
        let (back, services) = (self.back(), self.bridge.services());
        let owed = {
            let (root, order, op) = (folder.clone(), order.clone(), op.clone());
            Owed::new(back.clone(), move |why| {
                let failed = InputKind::Done {
                    order: order.clone(),
                    op: op.clone(),
                    result: git::failed(&why),
                };
                prepared_news(root, order, op, failed)
            })
        };
        let started = threads::spawn("order-worktree", move || {
            let root = folder;
            let login = login(&*services);
            let result = match git::open(&root, &login) {
                Ok(main) => prepared(
                    &main,
                    &root,
                    &order,
                    wanted,
                    run_folder,
                    &login,
                    cancel.clone(),
                    frozen.as_ref().map(FrozenDir::as_path),
                ),
                Err(error) => git::failed(&error),
            };
            measure_space(&back, &root);
            let input = ended(order.clone(), op.clone(), result, &cancel);
            owed.answer(prepared_news(root, order, op, input));
        });
        if let Err(why) = started {
            ide_core::diag::report("preparing an order's worktree", why);
        }
    }

    /// The preparation `op` of `order` ended: it is no longer in flight, and its factory hears of it.
    pub(super) fn setup_ended(&self, cx: &dyn Host, root: &Path, order: &OrderId, op: &OperationId, input: InputKind) {
        if self.folders.setup_runs(root, order, op) {
            self.folders.setup_gone(root, order);
        }
        self.input(cx, root, input);
    }
}

impl Folders {
    /// Notes the preparation `op` of `order` as in flight, with what stops it.
    pub(super) fn setup_started(&self, root: &Path, order: &OrderId, op: &OperationId) -> Cancel {
        let cancel = Cancel::new();
        if let Some(folder) = self.borrow_mut().get_mut(root) {
            folder.setups.insert(order.clone(), (op.clone(), cancel.clone()));
        }
        cancel
    }

    pub(super) fn setup_gone(&self, root: &Path, order: &OrderId) {
        if let Some(folder) = self.borrow_mut().get_mut(root) {
            folder.setups.remove(order);
        }
    }

    /// Whether the preparation `op` of `order` is still in flight; its own end answers for it then.
    pub(super) fn setup_runs(&self, root: &Path, order: &OrderId, op: &OperationId) -> bool {
        self.borrow()
            .get(root)
            .and_then(|f| f.setups.get(order))
            .is_some_and(|(running, _)| running == op)
    }

    /// Stops the preparations of the orders of `root` that no longer run.
    pub(super) fn stop_setups(&self, root: &Path) {
        let folders = self.borrow();
        let Some(folder) = folders.get(root) else { return };
        for (order, (_, cancel)) in &folder.setups {
            if stops(folder.factory.order(order)) {
                cancel.cancel();
            }
        }
    }
}

fn prepared_news(root: PathBuf, order: OrderId, op: OperationId, input: InputKind) -> Delivery {
    let input = Box::new(input);
    Delivery::Repository(root, RepositoryNews::Prepared { order, op, input })
}

/// The worktree made, the files copied and the setup command run.
#[expect(
    clippy::too_many_arguments,
    reason = "what one preparation needs, gathered on the main thread"
)]
fn prepared(
    main: &git::Repos,
    root: &Path,
    order: &OrderId,
    wanted: Preparation,
    run_folder: Option<PathBuf>,
    login: &[(String, String)],
    cancel: Cancel,
    frozen: Option<&Path>,
) -> OpResult {
    let Preparation {
        branch,
        base,
        target,
        copy,
        setup,
    } = wanted;
    let made = retry::patiently(
        |_again| git::make_worktree(main, root, order, &branch, &base, &target),
        |made| match made.as_ref().err().map(AsRef::as_ref) {
            Some(OpResult::Failed { fault }) => Some(fault.clone()),
            _ => None,
        },
    );
    let tree = match made {
        Ok(tree) => tree,
        Err(failed) => return *failed,
    };
    siblings::link(root, &tree.path);
    let mut copied = Vec::new();
    for path in &copy {
        if let Err(error) = freeze::copy_listed(root, &tree.path, path, &copy) {
            return git::failed(&error);
        }
        match manifest::hash(&root.join(path)) {
            Ok(hash) => copied.push(ManifestEntry::Copied {
                path: path.clone(),
                hash,
            }),
            Err(error) => return git::failed(&error),
        }
    }
    let setup = match setup.map(|run| {
        let place = Place {
            root: root.to_path_buf(),
            worktree: tree.path.clone(),
            frozen: frozen.map(Path::to_path_buf),
            folder: run_folder.unwrap_or_else(|| tree.path.with_extension("setup")),
        };
        let label = splat_i18n::tf("Einrichtung von „{}“", &[&tree.title]);
        let (job, copy) = Job::within(main, place, run, None, label, cancel, login)?;
        let job = Job {
            docker: Vec::new(),
            ..job
        };
        gates::run(&job, Some(&copy))
    }) {
        Some(Ok(outcome)) => Some(outcome),
        Some(Err(why)) => return git::failed(&why),
        None => None,
    };
    let base_tree = match git::tree_of_commit(main, &branch) {
        Ok(tree) => tree,
        Err(error) => return git::failed(&error),
    };
    let prepared = OpResult::Prepared {
        path: git::worktree_path(&tree.path),
        tree: base_tree,
        setup,
        copied: Manifest::new(copied).entries().to_vec(),
    };
    match git::mark_prepared(main, &tree.path, &prepared) {
        Ok(()) => prepared,
        Err(error) => git::failed(&error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_preparation_reaches_nothing_and_one_that_ran_its_result() {
        let (order, op) = (OrderId("o-1".into()), OperationId("op-1".into()));
        let cancel = Cancel::new();
        let ran = ended(order.clone(), op.clone(), OpResult::Removed, &cancel);
        assert!(matches!(
            ran,
            InputKind::Done {
                result: OpResult::Removed,
                ..
            }
        ));
        cancel.cancel();
        let stopped = ended(order, op, OpResult::Removed, &cancel);
        assert!(matches!(stopped, InputKind::Verified { reached: None, .. }));
    }

    #[test]
    fn a_preparation_goes_on_while_its_order_runs_or_the_mac_sleeps() {
        assert!(keeps_running(&Condition::Running));
        assert!(keeps_running(&Condition::Paused(PauseReason::Sleep)));
        for stopped in [
            Condition::Aborted,
            Condition::Paused(PauseReason::NoWindow),
            Condition::Paused(PauseReason::AppEnded),
            Condition::Paused(PauseReason::Quota),
        ] {
            assert!(!keeps_running(&stopped), "{stopped:?}");
        }
        assert!(stops(None));
    }
}
