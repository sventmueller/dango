//! Carrying out what a factory asks for (`ide_factory::Effect`): sessions on the main thread, git on the
//! lane of its repository, gates and the preparation of worktrees on threads of their own, files on the disk lane,
//! publishing to GitHub or GitLab in `publish`. Every
//! result comes back as an input with the order's id (E143); a result for an order whose folder is gone finds
//! nothing and is dropped.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_core::Cancel;
use ide_factory::checks::Cause;
use ide_factory::effect::{SandboxRun, ScanRange};
use ide_factory::event::{Action, OpResult};
use ide_factory::input::{RefChange, ReviewInput};
use ide_factory::{Effect, InputKind, OperationId, OrderId, RunId, SessionEvent};

use super::delivery::{Delivery, RepositoryNews};
use super::desk::Desk;
use super::launching::Wanted;
use super::not_run::NotRun;
use super::owed::Owed;
use super::sessions::Stop;
use super::{Back, Bridge, Folders, Leitstand, freeze, gates, git, manifest, notices, power, publish, retry, store};
use crate::Host;
use crate::model::faults::Stopped;

/// How long a job waits for the login shell's environment, read once at launch.
pub(super) const ENVIRONMENT_WAIT: Duration = Duration::from_secs(15);

/// What runs for a folder's orders besides their factory.
#[derive(Default)]
pub(super) struct Work {
    /// The main repository's refs before each order's running turn (E173).
    pub(super) snapshots: BTreeMap<OrderId, Result<ide_git::RefSnapshot, Cause>>,
    /// What stops each order's running gate (C67).
    gates: BTreeMap<OrderId, Cancel>,
    /// Where each order's builder asks for checks during its turn (E493).
    pub(super) desks: BTreeMap<OrderId, Desk>,
    /// The number of the last run of a gate or setup command, for its own folder.
    runs: u64,
}

/// What an effect needs to know of its order, read on the main thread.
#[derive(Clone)]
pub(super) struct Info {
    title: String,
    branch: String,
    pub(super) base_branch: String,
    worktree: Option<PathBuf>,
    pub(super) frozen: Option<PathBuf>,
}

/// The login shell's environment, waited for.
pub(super) fn login(services: &dyn crate::LoginHost) -> Vec<(String, String)> {
    services
        .wait_login(ENVIRONMENT_WAIT)
        .map(<[_]>::to_vec)
        .unwrap_or_default()
}

/// What the order hears of its operation `op` when the work for it is lost.
pub(super) fn lost(order: &OrderId, op: &OperationId) -> impl FnOnce(NotRun) -> InputKind + Send + 'static {
    let (order, op) = (order.clone(), op.clone());
    move |why| InputKind::Done {
        order,
        op,
        result: git::failed(&why),
    }
}

impl Leitstand {
    pub(super) fn effect(&self, cx: &dyn Host, root: &Path, effect: Effect) {
        if publish::handles(&effect) {
            return self.publish_effect(root, effect);
        }
        self.folders.close_desk(root, &effect);
        match effect {
            Effect::StartSession {
                order,
                role,
                entry,
                resume,
                worktree,
                frozen,
                ..
            } => self.start_session(
                root,
                Wanted {
                    order,
                    role,
                    entry,
                    resume,
                    worktree: PathBuf::from(worktree),
                    frozen: (!frozen.is_empty()).then(|| PathBuf::from(frozen)),
                },
            ),
            Effect::SendPrompt {
                order,
                session,
                prompt,
                text,
                schema,
            } => {
                if !self.send_prompt(root, &session, prompt, text, schema) {
                    let ended = InputKind::Session(order, session, SessionEvent::Exited);
                    self.input(cx, root, ended);
                }
            }
            Effect::StopTurn { session, .. } => self.sessions.borrow_mut().stop_session(&session, Stop::Turn),
            Effect::StopBackground { session, .. } => {
                self.sessions.borrow_mut().stop_session(&session, Stop::Background)
            }
            Effect::EndSession { session, .. } => self.sessions.borrow_mut().stop_session(&session, Stop::Session),
            Effect::AnswerRequest {
                session,
                request,
                answer,
                ..
            } => {
                self.sessions.borrow_mut().answer(&session, &request, &answer);
            }
            Effect::Notify { order, notice } => {
                let title = self.folders.info(root, &order).map(|i| i.title).unwrap_or_default();
                cx.notify(root, &order, title, notices::body(notice));
            }
            Effect::WakeLock { hold, running } => power::hold(self, root, hold, running),
            Effect::AddToDay { service, spend, .. } => self.add_to_day(cx, service.as_deref(), &spend),
            Effect::ReadDay { .. } => super::day::read_day(self, true),
            Effect::Confirm { hash } => self.confirm(root, hash),
            Effect::StopGate { order } => {
                if let Some(folder) = self.folders.borrow().get(root)
                    && let Some(cancel) = folder.work.gates.get(&order)
                {
                    cancel.cancel();
                }
            }
            Effect::WriteSpec { order, markdown } => self.folders.write_spec(root, &order, markdown),
            Effect::DeleteOrder { order } => self.folders.delete_order(root, &order),
            other => self.repository_effect(root, other),
        }
    }

    /// Effects on the repository and the worktree.
    fn repository_effect(&self, root: &Path, effect: Effect) {
        let info = effect.order().and_then(|order| self.folders.info(root, order));
        match effect {
            Effect::PrepareWorktree {
                order,
                op,
                branch,
                copy,
                setup,
                ..
            } => self.prepare(root, order, op, branch, copy, setup),
            Effect::FreezeConfig { order, paths } => self.freeze(root, order, paths),
            Effect::RunGate {
                order,
                run_id,
                index,
                name,
                run,
                images,
            } => self.run_gate(root, order, run_id, index, &name, run, images),
            Effect::SnapshotRefs { order } => {
                let (folder, id) = (root.to_path_buf(), order.clone());
                let owed = Owed::new(self.back(), move |why| {
                    Delivery::Repository(folder, RepositoryNews::Refs(id, Err(why.into())))
                });
                let folder = root.to_path_buf();
                self.bridge.on_lane(root, owed, move |main, _| {
                    let snapshot = main.and_then(|main| git::refs(&main)).map_err(cause);
                    Delivery::Repository(folder.clone(), RepositoryNews::Refs(order.clone(), snapshot))
                });
            }
            Effect::CompareRefs { order } => self.compare_refs(root, order, info.map(|i| i.branch).unwrap_or_default()),
            Effect::ReadManifest { order, copied } => {
                let (folder, id) = (root.to_path_buf(), order.clone());
                self.bridge.on_git(
                    root,
                    move |why| InputKind::Manifest(id, Err(why.into())),
                    move |main, _| {
                        let read = main.and_then(|main| manifest::read(&folder, &copied, &main.git));
                        InputKind::Manifest(order.clone(), read.map_err(cause))
                    },
                );
            }
            other => self.worktree_effect(root, other, info),
        }
    }

    /// Effects that work in an order's worktree or remove it.
    fn worktree_effect(&self, root: &Path, effect: Effect, info: Option<Info>) {
        let worktree = info.as_ref().and_then(|i| i.worktree.clone()).unwrap_or_default();
        let frozen = info.as_ref().and_then(|i| i.frozen.clone()).unwrap_or_default();
        let branch = info.as_ref().map(|i| i.branch.clone()).unwrap_or_default();
        let folder = root.to_path_buf();
        match effect {
            Effect::ScanSecrets { order, run_id, range } => {
                let desk = self.folders.desk(root, &order);
                let id = order.clone();
                self.bridge.on_git(
                    root,
                    move |why| InputKind::Scanned(id, run_id, Err(why.into())),
                    move |main, _| {
                        if let Some(desk) = &desk {
                            desk.quiet();
                        }
                        let since = match &range {
                            ScanRange::Pending => "HEAD".to_string(),
                            ScanRange::Diff { base, .. } => base.clone(),
                        };
                        let scan =
                            main.and_then(|main| git::scan(&main, &worktree, &since, &freeze::frozen_rules(&frozen)?));
                        InputKind::Scanned(order.clone(), run_id, scan.map_err(cause))
                    },
                )
            }
            Effect::Commit {
                order,
                op,
                message,
                parent,
            } => {
                let id = op.clone();
                self.operate(root, order, op, move |main| match git::open_in(main, &worktree) {
                    Ok(copy) => git::commit(&copy, &branch, &id, &message, &parent),
                    Err(error) => git::failed(&error),
                });
            }
            Effect::DiffNames {
                order,
                run_id,
                base,
                head,
            } => {
                let id = order.clone();
                self.bridge.on_git(
                    root,
                    move |why| InputKind::Diff(id, run_id, Err(why.into())),
                    move |main, _| {
                        let changes = main.and_then(|main| git::diff_names(&main, &base, &head));
                        InputKind::Diff(order.clone(), run_id, changes.map_err(cause))
                    },
                )
            }
            Effect::CollectReviewInput { order, base, head } => {
                let id = order.clone();
                self.bridge.on_git(
                    root,
                    move |why| InputKind::ReviewInput(id, Err(why.into())),
                    move |main, _| {
                        let input = main
                            .and_then(|main| git::open_in(&main, &worktree))
                            .and_then(|copy| git::review_input(&copy, &base, &head))
                            .map(|(diff, commits)| ReviewInput { diff, commits });
                        InputKind::ReviewInput(order.clone(), input.map_err(cause))
                    },
                )
            }
            Effect::RejectHunks { order, op, hunks } => {
                let base = self.folders.base_of(root, &order);
                self.operate(root, order, op, move |main| {
                    let rejected =
                        git::open_in(main, &worktree).and_then(|copy| git::reject_hunks(&copy, &base, &hunks));
                    match rejected {
                        Ok(()) => OpResult::Reversed,
                        Err(error) => git::failed(&error),
                    }
                });
            }
            other => self.merge_effect(&folder, other),
        }
    }

    /// Merging, taking over, removing and verifying.
    fn merge_effect(&self, root: &Path, effect: Effect) {
        let (folder, back) = (root.to_path_buf(), self.back());
        match effect {
            Effect::MergeTarget { order, op, .. } => {
                let id = order.clone();
                self.operate(root, order, op, move |main| match git::tree_of(&folder, &id) {
                    Some(tree) => git::merge_target(main, &tree),
                    None => git::stopped(Stopped::NoWorktree),
                });
            }
            Effect::CompareDiffs {
                order,
                run_id,
                old_base,
                old_head,
                new_base,
                new_head,
            } => {
                let id = order.clone();
                self.bridge.on_git(
                    root,
                    move |_| InputKind::Compared(id, run_id, false),
                    move |main, _| {
                        let same =
                            main.and_then(|main| git::same_diff(&main, (&old_base, &old_head), (&new_base, &new_head)));
                        let same = same.unwrap_or_else(|error| {
                            ide_core::diag::report("comparing an order's diff after a merge", error);
                            false
                        });
                        InputKind::Compared(order.clone(), run_id, same)
                    },
                )
            }
            Effect::TakeOver { order, op, head, .. } => {
                let id = order.clone();
                self.operate(root, order, op, move |main| match git::tree_of(&folder, &id) {
                    Some(tree) => git::take_over(main, &tree, &head),
                    None => git::stopped(Stopped::NoWorktree),
                });
            }
            Effect::RemoveCheckpoints { order, op, threads } => {
                let id = order.clone();
                self.operate(root, order, op, move |main| {
                    let worktree = git::tree_of(&folder, &id).map(|t| t.path);
                    git::remove_checkpoints(main, worktree.as_deref(), &threads)
                });
            }
            Effect::RemoveWorktree {
                order,
                op,
                path,
                branch,
                keep_branch,
                reports,
            } => {
                let desk = self.folders.desk(root, &order);
                self.folders.forget_refs(root, &order);
                let id = order.clone();
                self.operate(root, order, op, move |main| {
                    if let Some(desk) = &desk {
                        desk.quiet();
                    }
                    if let Err(error) = ide_factory::reports::keep(Path::new(&path), &folder, &id, &reports) {
                        ide_core::diag::report("keeping an order's reports", error);
                    }
                    let result = git::remove_worktree(main, &folder, &id, &path, &branch, keep_branch);
                    measure_space(&back, &folder);
                    result
                });
            }
            Effect::Verify { ref order, ref op, .. } if self.folders.setup_runs(root, order, op) => {}
            Effect::Verify {
                order,
                op,
                action,
                target,
            } => self.bridge.on_git(root, lost(&order, &op), move |main, _| {
                let (order, op) = (order.clone(), op.clone());
                match main.and_then(|main| git::verify(&main, &folder, &order, &action, &target)) {
                    Ok(reached) => InputKind::Verified { order, op, reached },
                    Err(error) => InputKind::Done {
                        order,
                        op,
                        result: git::failed(&error),
                    },
                }
            }),
            _ => {}
        }
    }

    /// Runs the operation `op` of `order` on the lane of its repository. Before it is tried again it is checked whether
    /// the try before reached its target after all, as after a restart, so nothing happens twice (E167).
    fn operate(
        &self,
        root: &Path,
        order: OrderId,
        op: OperationId,
        mut work: impl FnMut(&git::Repos) -> OpResult + Send + 'static,
    ) {
        let begun = self.with_order(root, &order, |o| o.work().open_operation(&op).cloned());
        // The folder can be gone while the branch is not, and removing both again does no harm.
        let checked = begun.flatten().filter(|a| !matches!(a, Action::RemoveWorktree { .. }));
        let folder = root.to_path_buf();
        self.bridge.on_git(root, lost(&order, &op), move |main, again| {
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

    fn compare_refs(&self, root: &Path, order: OrderId, branch: String) {
        let before = self
            .folders
            .borrow()
            .get(root)
            .and_then(|f| f.work.snapshots.get(&order).cloned());
        let id = order.clone();
        self.bridge.on_git(
            root,
            move |why| InputKind::Refs(id, Err(why.into())),
            move |main, _| {
                let after = main.and_then(|main| git::refs(&main)).map_err(cause);
                InputKind::Refs(order.clone(), refs_changed(before.clone(), after, &branch))
            },
        );
    }

    /// Freezes the agent configuration of the working copy for the order (E172).
    fn freeze(&self, root: &Path, order: OrderId, patterns: Vec<String>) {
        let Some(project) = self.folders.project(root) else {
            return;
        };
        let into = store::frozen(&project, &order);
        let root = root.to_path_buf();
        let owed = {
            let (root, order) = (root.clone(), order.clone());
            Owed::new(self.back(), move |why| {
                Delivery::Input(root, Box::new(InputKind::Frozen(order, Err(why.into()))))
            })
        };
        let queued = ide_core::lane::DISK.try_run(move || {
            let frozen = freeze::freeze(&root, &patterns, &into)
                .map(|dir| dir.to_string_lossy().into_owned())
                .map_err(cause);
            owed.answer(Delivery::Input(root, Box::new(InputKind::Frozen(order, frozen))));
        });
        if queued.is_err() {
            ide_core::diag::report("freezing an order's configuration", "the disk lane took no more work");
        }
    }

    /// Runs a gate command in the worktree under the gate sandbox (E187), stoppable through `StopGate`.
    #[expect(clippy::too_many_arguments, reason = "the fields of the effect, one by one")]
    fn run_gate(
        &self,
        root: &Path,
        order: OrderId,
        run_id: RunId,
        index: usize,
        name: &str,
        run: SandboxRun,
        images: Option<String>,
    ) {
        let Some(info) = self.folders.info(root, &order) else {
            return;
        };
        let Some(folder) = self.folders.next_run(root, &order) else {
            return;
        };
        let cancel = Cancel::new();
        if let Some(f) = self.folders.borrow_mut().get_mut(root) {
            f.work.gates.insert(order.clone(), cancel.clone());
        }
        let label = splat_i18n::tf("Prüfstation {} von „{}“", &[name, &info.title]);
        let root = root.to_path_buf();
        let services = self.bridge.services();
        let owed = {
            let (root, order) = (root.clone(), order.clone());
            Owed::new(self.back(), move |why| {
                let lost = InputKind::GateDone {
                    order,
                    run_id,
                    index,
                    outcome: Err(why.into()),
                };
                Delivery::Input(root, Box::new(lost))
            })
        };
        let started = crate::spawn("order-gate", move || {
            let login = login(&*services);
            let place = gates::Place {
                root: root.clone(),
                worktree: info.worktree.clone().unwrap_or_default(),
                frozen: info.frozen.clone(),
                folder,
            };
            let images = images.map(|dir| gates::images_folder(&dir, &ide_core::paths::home()));
            let outcome = gates::Job::at(place, run, images, label, cancel, &login)
                .and_then(|(job, copy)| gates::run(&job, Some(&copy)))
                .map_err(cause);
            owed.answer(Delivery::Input(
                root,
                Box::new(InputKind::GateDone {
                    order,
                    run_id,
                    index,
                    outcome,
                }),
            ));
        });
        if let Err(why) = started {
            ide_core::diag::report("running an order's gate", why);
        }
    }
}

impl Folders {
    pub(super) fn info(&self, root: &Path, order: &OrderId) -> Option<Info> {
        let folders = self.borrow();
        let order = folders.get(root)?.factory.order(order)?;
        Some(Info {
            title: order.title().to_string(),
            branch: order.id().branch(),
            base_branch: order.base().branch.clone(),
            worktree: order.work().worktree().map(PathBuf::from),
            frozen: order.work().frozen().map(PathBuf::from),
        })
    }

    /// Lets the snapshot of the refs before the last turn of `order` go, which works no more.
    fn forget_refs(&self, root: &Path, order: &OrderId) {
        if let Some(folder) = self.borrow_mut().get_mut(root) {
            folder.work.snapshots.remove(order);
        }
    }

    pub(super) fn project(&self, root: &Path) -> Option<PathBuf> {
        self.borrow().get(root).map(|f| f.project.clone())
    }

    /// The next run's own folder of `order`.
    pub(super) fn next_run(&self, root: &Path, order: &OrderId) -> Option<PathBuf> {
        let mut folders = self.borrow_mut();
        let folder = folders.get_mut(root)?;
        folder.work.runs += 1;
        Some(store::run_folder(&folder.project, order, folder.work.runs))
    }

    pub(super) fn base_of(&self, root: &Path, order: &OrderId) -> String {
        let folders = self.borrow();
        folders
            .get(root)
            .and_then(|f| f.factory.order(order))
            .map(|o| o.base().commit.clone())
            .unwrap_or_default()
    }

    pub(super) fn write_spec(&self, root: &Path, order: &OrderId, markdown: String) {
        let Some(project) = self.project(root) else { return };
        let file = store::spec_file(&project, order);
        let queued = ide_core::lane::DISK.try_run(move || {
            if let Err(error) = store::write_atomically(&file, markdown.as_bytes()) {
                ide_core::diag::report("writing an order's specification", error);
            }
        });
        if queued.is_err() {
            ide_core::diag::report("writing an order's specification", "the disk lane took no more work");
        }
    }

    /// Removes what the app keeps of the deleted `order`, in the app's data folder and the project folder.
    pub(super) fn delete_order(&self, root: &Path, order: &OrderId) {
        if let Some(folder) = self.borrow_mut().get_mut(root) {
            folder.diffs.forget(order);
        }
        let Some(project) = self.project(root) else { return };
        let (root, order) = (root.to_path_buf(), order.clone());
        let queued = ide_core::lane::DISK.try_run(move || {
            if let Err(error) = store::delete_order(&project, &order) {
                ide_core::diag::report("deleting an order's log", error);
            }
            if let Err(error) = ide_factory::reports::remove(&root, &order) {
                ide_core::diag::report("deleting an order's reports", error);
            }
        });
        if queued.is_err() {
            ide_core::diag::report("deleting an order", "the disk lane took no more work");
        }
    }
}

impl Bridge {
    /// Runs `job` with the folder's repository on that repository's lane, once the login shell's environment is known,
    /// and hands what it gives to the factory, or what `lost` makes of the reason when the job is lost. A fault that
    /// goes away by itself has `job` run again, which hears so (E519).
    pub(super) fn on_git(
        &self,
        root: &Path,
        lost: impl FnOnce(NotRun) -> InputKind + Send + 'static,
        mut job: impl FnMut(ide_git::Result<git::Repos>, bool) -> InputKind + Send + 'static,
    ) {
        let (folder, id) = (root.to_path_buf(), root.to_path_buf());
        let owed = Owed::new(self.back(), move |why| Delivery::Input(id, Box::new(lost(why))));
        self.on_lane(root, owed, move |main, again| {
            Delivery::Input(folder.clone(), Box::new(job(main, again)))
        });
    }

    /// [`Bridge::on_git`] for a job whose answer `owed` is any delivery.
    pub(super) fn on_lane(
        &self,
        root: &Path,
        owed: Owed,
        mut job: impl FnMut(ide_git::Result<git::Repos>, bool) -> Delivery + Send + 'static,
    ) {
        self.queue_git(root, move |root, login| {
            let tried = |again: bool| job(git::open(root, login), again);
            owed.answer(retry::patiently(tried, Delivery::fault));
        });
    }

    /// Runs `job` on the lane of the repository of `root` with the login shell's environment once it is known.
    pub(super) fn queue_git(&self, root: &Path, job: impl FnOnce(&Path, &'static [(String, String)]) + Send + 'static) {
        let (lanes, root) = (self.git.clone(), root.to_path_buf());
        self.with_environment(move |login| {
            let folder = root.clone();
            if let Err(refused) = lanes.run(&root, move || job(&folder, login)) {
                ide_core::diag::report("queueing an order's git", format!("{refused:?}"));
            }
        });
    }
}

/// What changed since the snapshot `before`, or why nobody can tell: without one, as after a restart, the comparison
/// says nothing.
fn refs_changed(
    before: Option<Result<ide_git::RefSnapshot, Cause>>,
    after: Result<ide_git::RefSnapshot, Cause>,
    branch: &str,
) -> Result<Vec<RefChange>, Cause> {
    let before = before.unwrap_or_else(|| Err(NotRun::NoRefsBefore.into()))?;
    Ok(git::ref_changes(&before, &after?, branch))
}

/// Why a check has no result after `error`.
fn cause(error: impl Into<NotRun>) -> Cause {
    error.into().into()
}

/// Measures the space the folder's worktrees take on the upkeep lane and hands it to the fleet line (R68).
pub(super) fn measure_space(back: &Back, root: &Path) {
    let size = manifest::Size::of(ide_git::thread_trees::folder(root));
    measure_on(back.clone(), root.to_path_buf(), size);
}

/// Measures on in steps, so the settings and the state the lane also writes wait for none of the gigabytes a build
/// folder holds.
fn measure_on(back: Back, root: PathBuf, mut size: manifest::Size) {
    let queued = ide_core::lane::UPKEEP.try_run(move || {
        if size.step() {
            measure_on(back, root, size);
        } else {
            back.deliver(Delivery::Repository(root, RepositoryNews::Space(size.bytes())));
        }
    });
    if queued.is_err() {
        ide_core::diag::report("measuring the worktrees of orders", "the upkeep lane took no more work");
    }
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
        assert_eq!(
            refs_changed(Some(Ok(snapshot())), Ok(snapshot()), "order/o-1"),
            Ok(Vec::new())
        );
        assert!(refs_changed(None, Ok(snapshot()), "order/o-1").is_err());
        assert_eq!(
            refs_changed(Some(failed("before")), Ok(snapshot()), "order/o-1"),
            failed("before")
        );
        assert_eq!(
            refs_changed(Some(Ok(snapshot())), failed("after"), "order/o-1"),
            failed("after")
        );
    }
}
