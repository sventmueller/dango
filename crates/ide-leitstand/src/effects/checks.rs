//! What an order wants to know of its worktree, its repository and its commands, and the agent configuration it gets.

use std::path::{Path, PathBuf};

use ide_core::Cancel;
use ide_factory::checks::Cause;
use ide_factory::effect::{CheckEffect, SandboxRun, ScanRange};
use ide_factory::ids::{BranchName, CommitHash, FrozenDir, WorktreePath};
use ide_factory::input::RefChange;
use ide_factory::{InputKind, OrderId, RunId};

use super::cause;
use crate::delivery::{Delivery, RepositoryNews};
use crate::environment::login;
use crate::job::{Job, Place};
use crate::not_run::NotRun;
use crate::owed::Owed;
use crate::state::Bridge;
use crate::{Leitstand, freeze, gates, git, manifest, store, threads};

/// A gate command to run, as the effect names it.
struct Gate {
    order: OrderId,
    run_id: RunId,
    index: usize,
    name: String,
    run: SandboxRun,
    images: Option<String>,
    worktree: WorktreePath,
    frozen: FrozenDir,
}

/// Runs what an order wants to know.
pub(super) struct Checks<'a>(pub(super) &'a Leitstand);

impl Checks<'_> {
    pub(super) fn run(&self, root: &Path, effect: CheckEffect) {
        match effect {
            CheckEffect::FreezeConfig { order, paths } => self.freeze(root, order, paths),
            CheckEffect::SnapshotRefs { order } => self.snapshot_refs(root, order),
            CheckEffect::CompareRefs { order } => self.compare_refs(root, order),
            CheckEffect::ScanSecrets {
                order,
                run_id,
                range,
                worktree,
                frozen,
            } => self.scan_secrets(root, order, run_id, range, worktree, frozen),
            CheckEffect::DiffNames {
                order,
                run_id,
                base,
                head,
            } => self.0.bridge.diff_names(root, order, run_id, base, head),
            CheckEffect::RunGate {
                order,
                run_id,
                index,
                name,
                run,
                images,
                worktree,
                frozen,
            } => self.run_gate(
                root,
                Gate {
                    order,
                    run_id,
                    index,
                    name,
                    run,
                    images,
                    worktree,
                    frozen,
                },
            ),
            CheckEffect::StopGate { order } => {
                if let Some(folder) = self.0.folders.borrow().get(root)
                    && let Some(cancel) = folder.work.gates.get(&order)
                {
                    cancel.cancel();
                }
            }
            CheckEffect::CollectReviewInput {
                order,
                base,
                head,
                worktree,
            } => self.0.bridge.review_input(root, order, base, head, worktree),
            CheckEffect::ReadManifest { order, copied } => self.0.bridge.read_manifest(root, order, copied),
            CheckEffect::CompareDiffs {
                order,
                run_id,
                old_base,
                old_head,
                new_base,
                new_head,
            } => self.0.bridge.compare_diffs(
                root,
                order,
                run_id,
                git::Span {
                    base: old_base,
                    head: old_head,
                },
                git::Span {
                    base: new_base,
                    head: new_head,
                },
            ),
        }
    }

    fn snapshot_refs(&self, root: &Path, order: OrderId) {
        let (folder, id) = (root.to_path_buf(), order.clone());
        let owed = Owed::new(self.0.back(), move |why| {
            Delivery::Repository(folder, RepositoryNews::Refs(id, Err(why.into())))
        });
        let folder = root.to_path_buf();
        self.0.bridge.on_lane(root, owed, move |main, _| {
            let snapshot = main.and_then(|main| git::refs(&main)).map_err(cause);
            Delivery::Repository(folder.clone(), RepositoryNews::Refs(order.clone(), snapshot))
        });
    }

    fn compare_refs(&self, root: &Path, order: OrderId) {
        let before = self
            .0
            .folders
            .borrow()
            .get(root)
            .and_then(|f| f.work.snapshots.get(&order).cloned());
        let id = order.clone();
        self.0.bridge.on_git(
            root,
            move |why| InputKind::Refs(id, Err(why.into())),
            move |main, _| {
                let after = main.and_then(|main| git::refs(&main)).map_err(cause);
                InputKind::Refs(order.clone(), refs_changed(before.clone(), after, &order.branch()))
            },
        );
    }

    fn scan_secrets(
        &self,
        root: &Path,
        order: OrderId,
        run_id: RunId,
        range: ScanRange,
        worktree: WorktreePath,
        frozen: FrozenDir,
    ) {
        let desk = self.0.folders.desk(root, &order);
        let (folder, id) = (root.to_path_buf(), order.clone());
        self.0.bridge.on_git(
            root,
            move |why| InputKind::Scanned(id, run_id, Err(why.into())),
            move |main, _| {
                if let Some(desk) = &desk {
                    desk.quiet();
                }
                let scan = main.and_then(|main| {
                    let rules = freeze::frozen_rules(frozen.as_path())?;
                    let range = git::own_range(&main, &folder, &order, &range)?;
                    git::scan(&main, worktree.as_path(), &range, &rules)
                });
                InputKind::Scanned(order.clone(), run_id, scan.map_err(cause))
            },
        );
    }

    /// Freezes the agent configuration of the working copy for the order.
    fn freeze(&self, root: &Path, order: OrderId, patterns: Vec<String>) {
        let Some(project) = self.0.folders.project(root) else {
            return;
        };
        let into = store::frozen(&project, &order);
        let root = root.to_path_buf();
        let owed = {
            let (root, order) = (root.clone(), order.clone());
            Owed::new(self.0.back(), move |why| {
                Delivery::Input(root, Box::new(InputKind::Frozen(order, Err(why.into()))))
            })
        };
        let queued = ide_core::lane::DISK.try_run(move || {
            let frozen = freeze::freeze(&root, &patterns, &into)
                .map(|dir| FrozenDir::new(dir.to_string_lossy()))
                .map_err(cause);
            owed.answer(Delivery::Input(root, Box::new(InputKind::Frozen(order, frozen))));
        });
        if queued.is_err() {
            ide_core::diag::report("freezing an order's configuration", "the disk lane took no more work");
        }
    }

    /// Runs a gate command in the worktree under the gate sandbox, stoppable through `StopGate`.
    fn run_gate(&self, root: &Path, gate: Gate) {
        let title = self.0.with_order(root, &gate.order, |o| o.title().to_string());
        let (Some(title), Some(folder)) = (title, self.0.folders.next_run(root, &gate.order)) else {
            return;
        };
        let cancel = Cancel::new();
        if let Some(f) = self.0.folders.borrow_mut().get_mut(root) {
            f.work.gates.insert(gate.order.clone(), cancel.clone());
        }
        let label = splat_i18n::tf("Prüfstation {} von „{}“", &[&gate.name, &title]);
        let services = self.0.bridge.services();
        let owed = {
            let (root, order, run_id, index) = (root.to_path_buf(), gate.order.clone(), gate.run_id, gate.index);
            Owed::new(self.0.back(), move |why| {
                Delivery::Input(root, Box::new(gate_done(order, run_id, index, Err(why.into()))))
            })
        };
        let root = root.to_path_buf();
        let started = threads::spawn("order-gate", move || {
            let login = login(&*services);
            let place = Place {
                root: root.clone(),
                worktree: gate.worktree.as_path().to_path_buf(),
                frozen: Some(gate.frozen.as_path().to_path_buf()),
                folder,
            };
            let images = images_of(gate.images);
            let outcome = Job::at(place, gate.run, images, label, cancel, &login)
                .and_then(|(job, copy)| gates::run(&job, Some(&copy)))
                .map_err(cause);
            let done = gate_done(gate.order, gate.run_id, gate.index, outcome);
            owed.answer(Delivery::Input(root, Box::new(done)));
        });
        if let Err(why) = started {
            ide_core::diag::report("running an order's gate", why);
        }
    }
}

impl Bridge {
    fn diff_names(&self, root: &Path, order: OrderId, run_id: RunId, base: CommitHash, head: CommitHash) {
        let id = order.clone();
        self.on_git(
            root,
            move |why| InputKind::Diff(id, run_id, Err(why.into())),
            move |main, _| {
                let changes = main.and_then(|main| git::diff_names(&main, &base, &head));
                InputKind::Diff(order.clone(), run_id, changes.map_err(cause))
            },
        );
    }

    fn review_input(&self, root: &Path, order: OrderId, base: CommitHash, head: CommitHash, worktree: WorktreePath) {
        let id = order.clone();
        self.on_git(
            root,
            move |why| InputKind::ReviewInput(id, Err(why.into())),
            move |main, _| {
                let input = main
                    .and_then(|main| git::open_in(&main, worktree.as_path()))
                    .and_then(|copy| git::review_input(&copy, &base, &head));
                InputKind::ReviewInput(order.clone(), input.map_err(cause))
            },
        );
    }

    fn read_manifest(&self, root: &Path, order: OrderId, copied: Vec<String>) {
        let (folder, id) = (root.to_path_buf(), order.clone());
        self.on_git(
            root,
            move |why| InputKind::Manifest(id, Err(why.into())),
            move |main, _| {
                let read = main.and_then(|main| manifest::read(&folder, &copied, &main.git));
                InputKind::Manifest(order.clone(), read.map_err(cause))
            },
        );
    }

    fn compare_diffs(&self, root: &Path, order: OrderId, run_id: RunId, old: git::Span, new: git::Span) {
        let id = order.clone();
        self.on_git(
            root,
            move |_| InputKind::Compared(id, run_id, false),
            move |main, _| {
                let same = main.and_then(|main| git::same_diff(&main, &old, &new));
                // Two diffs nobody could compare count as different, so the user accepts the order again.
                let same = same.unwrap_or_else(|error| {
                    ide_core::diag::report("comparing an order's diff after a merge", error);
                    false
                });
                InputKind::Compared(order.clone(), run_id, same)
            },
        );
    }
}

fn images_of(images: Option<String>) -> Option<PathBuf> {
    images.map(|dir| gates::images_folder(&dir, &ide_core::paths::home()))
}

fn gate_done(
    order: OrderId,
    run_id: RunId,
    index: usize,
    outcome: Result<ide_factory::gates::CommandOutcome, Cause>,
) -> InputKind {
    InputKind::GateDone {
        order,
        run_id,
        index,
        outcome,
    }
}

/// What changed since the snapshot `before`, or why nobody can tell: without one, as after a restart, the comparison
/// says nothing.
fn refs_changed(
    before: Option<Result<ide_git::RefSnapshot, Cause>>,
    after: Result<ide_git::RefSnapshot, Cause>,
    branch: &BranchName,
) -> Result<Vec<RefChange>, Cause> {
    let before = before.unwrap_or_else(|| Err(NotRun::NoRefsBefore.into()))?;
    Ok(git::ref_changes(&before, &after?, branch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed<T>(why: &str) -> Result<T, Cause> {
        Err(ide_core::explain::Explained(why.into()).into())
    }

    #[test]
    fn refs_are_compared_only_with_a_snapshot_before_and_one_after() {
        let snapshot = ide_git::RefSnapshot::default;
        let own = OrderId("o-1".into()).branch();
        assert_eq!(refs_changed(Some(Ok(snapshot())), Ok(snapshot()), &own), Ok(Vec::new()));
        assert!(refs_changed(None, Ok(snapshot()), &own).is_err());
        assert_eq!(
            refs_changed(Some(failed("before")), Ok(snapshot()), &own),
            failed("before")
        );
        assert_eq!(
            refs_changed(Some(Ok(snapshot())), failed("after"), &own),
            failed("after")
        );
    }
}
