//! Carrying out what a factory asks for (`ide_factory::Effect`): sessions on the main thread, git on the
//! lane of its repository, gates and the preparation of worktrees on threads of their own, files on the disk lane,
//! publishing to GitHub or GitLab in `publish`. Every
//! result comes back as an input with the order's id (E143); a result for an order whose folder is gone finds
//! nothing and is dropped. Each group of effects is matched without a catch-all, so one nobody carries out does not
//! compile.

use std::path::{Path, PathBuf};

use ide_factory::checks::Cause;
use ide_factory::effect::{AppEffect, SessionEffect};
use ide_factory::{Effect, InputKind, OrderId};

use super::delivery::Delivery;
use super::not_run::NotRun;
use super::owed::Owed;
use super::session_links::Stop;
use super::session_start::Wanted;
use super::state::{Bridge, Folders};
use super::{Leitstand, day_keeping, git, notices, retry, store, wake_lock};
use crate::Host;

mod checks;
mod operations;

impl Leitstand {
    pub(super) fn effect(&self, cx: &dyn Host, root: &Path, effect: Effect) {
        self.folders.close_desk(root, &effect);
        match effect {
            Effect::Session(effect) => self.session_effect(cx, root, effect),
            Effect::Check(effect) => checks::Checks(self).run(root, effect),
            Effect::Operation(effect) => operations::Operations(self).run(root, effect),
            Effect::Publish(effect) => self.publish_effect(root, effect),
            Effect::App(effect) => self.app_effect(cx, root, effect),
        }
    }

    fn session_effect(&self, cx: &dyn Host, root: &Path, effect: SessionEffect) {
        match effect {
            SessionEffect::StartSession {
                order,
                start,
                role,
                entry,
                resume,
                worktree,
                frozen,
                read_only: _,
                subagents: _,
                tools: _,
                budget_usd: _,
                checkpoint_thread: _,
            } => self.start_session(
                root,
                Wanted {
                    order,
                    start,
                    role,
                    entry,
                    resume,
                    worktree: worktree.as_path().to_path_buf(),
                    frozen: frozen.as_path().to_path_buf(),
                },
            ),
            SessionEffect::SendPrompt {
                order,
                session,
                prompt,
                text,
                schema,
            } => {
                if let Err(why) = self.send_prompt(root, &session, prompt, text, schema) {
                    self.input(cx, root, InputKind::Session(order, session, why));
                }
            }
            SessionEffect::StopTurn { session, .. } => self.sessions.borrow_mut().stop_session(&session, Stop::Turn),
            SessionEffect::StopBackground { session, .. } => {
                self.sessions.borrow_mut().stop_session(&session, Stop::Background)
            }
            SessionEffect::EndSession { session, .. } => {
                self.sessions.borrow_mut().stop_session(&session, Stop::Session)
            }
            SessionEffect::AnswerRequest {
                order,
                session,
                request,
                answer,
            } => {
                let unanswered = self.sessions.borrow_mut().answer(&session, &request, &answer);
                if let Some(event) = unanswered {
                    self.input(cx, root, InputKind::Session(order, session, event));
                }
            }
        }
    }

    fn app_effect(&self, cx: &dyn Host, root: &Path, effect: AppEffect) {
        match effect {
            AppEffect::Notify { order, notice } => {
                // An order deleted since then needs no notification.
                if let Some(title) = self.with_order(root, &order, |o| o.title().to_string()) {
                    cx.notify(root, &order, title, notices::body(notice));
                }
            }
            AppEffect::WakeLock { hold, running } => wake_lock::hold(self, root, hold, running),
            AppEffect::AddToDay { service, spend, .. } => self.add_to_day(cx, service.as_deref(), &spend),
            AppEffect::ReadDay { .. } => day_keeping::read_day(self, true),
            AppEffect::Confirm { hash } => self.confirm(root, hash),
            AppEffect::WriteSpec { order, markdown } => self.folders.write_spec(root, &order, markdown),
            AppEffect::DeleteOrder { order } => self.folders.delete_order(root, &order),
        }
    }
}

impl Folders {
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
    /// goes away by itself has `job` run again, which hears so.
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

/// Why a check has no result after `error`.
fn cause(error: impl Into<NotRun>) -> Cause {
    error.into().into()
}
