//! The steps of the folders' factories: an input goes to its factory, the step's log entries to the disk lane, and its
//! effects run once they are written (E167); the ticks go on while an order runs (E168).

use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_factory::effect::{AppEffect, CheckEffect, SessionEffect};
use ide_factory::{Effect, Input, InputKind, Step};

use super::delivery::{AppNews, Delivery, LogNews};
use super::{Leitstand, accounts, learned, rules, store, wake_lock};
use crate::Host;

/// How often running orders are looked at for their limits.
const TICK: Duration = Duration::from_secs(1);

/// How many ticks pass between two readings of the workflow file, which a `git pull` may change.
const RULES_EVERY: u64 = 10;

impl Leitstand {
    /// Hands `kind` to the factory of `root`, after the inputs that wait already.
    pub(super) fn input(&self, cx: &dyn Host, root: &Path, kind: InputKind) {
        self.inbox
            .put(root.to_path_buf(), kind, |root, kind| self.handle(cx, &root, kind));
    }

    pub(super) fn handle(&self, cx: &dyn Host, root: &Path, kind: InputKind) {
        if self.shared.borrow().quitting && !matches!(kind, InputKind::Quit) {
            return;
        }
        let incoming = if let InputKind::NewOrder { id, .. } = &kind {
            self.arriving.borrow_mut().remove(id);
            Some(id.clone())
        } else {
            None
        };
        let at = self.clock.now();
        let step = {
            let mut folders = self.folders.borrow_mut();
            let Some(folder) = folders.get_mut(root) else { return };
            let stage = rules::stage(&folder.factory);
            folder.factory.set_stage(stage);
            let step = folder.factory.handle(Input::new(at, kind));
            folder.revision += 1;
            if !step.refusals.is_empty() {
                folder.refusals.clone_from(&step.refusals);
                folder.learned.forget_refused(&step.refusals);
            }
            step
        };
        if let Some(id) = incoming
            && !step.log.iter().any(|entry| entry.order == id)
            && let Some(state) = self.intake.borrow_mut().folders.get_mut(root)
            && let Some(url) = state.claimed.remove(&id)
        {
            state.refused.insert(id, url);
        }
        let ended = learned::ended(&step.log);
        self.after(cx, root, step);
        self.folders.stop_setups(root);
        self.end_unwanted_starts(root);
        self.learn(root, &ended);
        accounts::ask_for_share(self, root);
        self.changed(root);
        self.keep_ticking();
    }

    /// Writes the step's log entries, then runs its effects; effects of orders whose log could not be written do not
    /// run, and their orders hear of it.
    pub(super) fn after(&self, cx: &dyn Host, root: &Path, step: Step) {
        let Step { log, effects, .. } = step;
        if log.is_empty() && effects.is_empty() {
            return;
        }
        if log.is_empty() && self.writing.get() == 0 {
            return self.run_effects(cx, root, effects, &store::Appended::default());
        }
        let Some(project) = self.folders.borrow().get(root).map(|f| f.project.clone()) else {
            return;
        };
        let claims: Vec<_> = self
            .intake
            .borrow()
            .folders
            .get(root)
            .map(|state| {
                log.iter()
                    .filter(|entry| entry.seq == 0)
                    .filter_map(|entry| Some((entry.order.clone(), state.claimed.get(&entry.order)?.clone())))
                    .collect()
            })
            .unwrap_or_default();
        let groups = store::group(&project, &log);
        let unwritten = store::Appended {
            failed: groups.iter().map(store::Group::failure).collect(),
            ..store::Appended::default()
        };
        let (root_for_job, effects_for_job) = (root.to_path_buf(), effects.clone());
        self.writing.set(self.writing.get() + 1);
        let back = self.back();
        let queued = ide_core::lane::DISK.try_run(move || {
            let appended = store::append_all(&groups);
            super::intake::commit_claims(&project, claims, &appended);
            let effects = effects_for_job;
            back.deliver(Delivery::Logs(root_for_job, LogNews::Written { effects, appended }));
        });
        if queued.is_err() {
            self.writing.set(self.writing.get().saturating_sub(1));
            ide_core::diag::report("writing an order log", "the disk lane took no more work");
            self.run_effects(cx, root, effects, &unwritten);
        }
    }

    /// Runs a step's effects; once the app quits, only those that stop work or keep the books, and the others stay
    /// begun in the log for the restart to check.
    pub(super) fn run_effects(&self, cx: &dyn Host, root: &Path, effects: Vec<Effect>, appended: &store::Appended) {
        let quitting = self.shared.borrow().quitting;
        for effect in effects {
            if effect.order().is_some_and(|order| appended.holds_back(order))
                || (quitting && !runs_while_quitting(&effect))
            {
                continue;
            }
            self.effect(cx, root, effect);
        }
        for failure in &appended.failed {
            self.input(cx, root, InputKind::LogFailed(failure.clone()));
        }
    }

    pub(super) fn changed(&self, root: &Path) {
        self.listeners.tell(root);
    }

    /// Starts the ticks while an order runs or waits for a new day's budget; they stop by themselves once none does.
    pub(super) fn keep_ticking(&self) {
        if self.shared.borrow().ticking || !(self.folders.any_running() || self.folders.any_waits_for_day()) {
            return;
        }
        self.shared.borrow_mut().ticking = true;
        self.back().deliver_after(TICK, Delivery::App(AppNews::Tick));
    }

    pub(super) fn tick(&self, cx: &dyn Host) {
        let count = {
            let mut shared = self.shared.borrow_mut();
            shared.ticking = false;
            shared.ticks += 1;
            shared.ticks
        };
        if self.shared.borrow().quitting {
            return;
        }
        wake_lock::poll_battery(self, cx);
        self.roll_day(cx);
        let roots: Vec<PathBuf> = self.folders.borrow().keys().cloned().collect();
        for root in &roots {
            self.input(cx, root, InputKind::Tick);
        }
        if count.is_multiple_of(RULES_EVERY) {
            self.reload_all_rules();
        }
        self.keep_ticking();
    }

    /// Hands `kind` to every folder's factory.
    pub(super) fn broadcast(&self, cx: &dyn Host, kind: &InputKind) {
        for root in self.folders.roots() {
            self.input(cx, &root, kind.clone());
        }
    }
}

/// Whether `effect` still runs once the app quits: it stops work, lets the wake lock go or adds to the daily account,
/// and starts nothing the supervisor's shutdown would cut short.
fn runs_while_quitting(effect: &Effect) -> bool {
    match effect {
        Effect::Session(effect) => match effect {
            SessionEffect::StopTurn { .. }
            | SessionEffect::StopBackground { .. }
            | SessionEffect::EndSession { .. } => true,
            SessionEffect::StartSession { .. }
            | SessionEffect::SendPrompt { .. }
            | SessionEffect::AnswerRequest { .. } => false,
        },
        Effect::Check(effect) => matches!(effect, CheckEffect::StopGate { .. }),
        Effect::Operation(_) | Effect::Publish(_) => false,
        Effect::App(effect) => match effect {
            AppEffect::AddToDay { .. } => true,
            AppEffect::WakeLock { hold, .. } => !hold,
            AppEffect::Notify { .. }
            | AppEffect::ReadDay { .. }
            | AppEffect::Confirm { .. }
            | AppEffect::WriteSpec { .. }
            | AppEffect::DeleteOrder { .. } => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use ide_factory::ids::CommitHash;
    use ide_factory::{OrderId, SessionKey};

    use super::*;

    #[test]
    fn quitting_runs_only_what_stops_work_or_keeps_the_books() {
        let order = OrderId("o-1".into());
        let session = SessionKey("k".into());
        let stops = [
            Effect::Session(SessionEffect::StopTurn {
                order: order.clone(),
                session: session.clone(),
            }),
            Effect::Session(SessionEffect::EndSession {
                order: order.clone(),
                session,
            }),
            Effect::Check(CheckEffect::StopGate { order: order.clone() }),
            Effect::App(AppEffect::WakeLock {
                hold: false,
                running: 0,
            }),
        ];
        assert!(stops.iter().all(runs_while_quitting));
        let starts = [
            Effect::App(AppEffect::WakeLock { hold: true, running: 1 }),
            Effect::Check(CheckEffect::SnapshotRefs { order: order.clone() }),
            Effect::Check(CheckEffect::DiffNames {
                order: order.clone(),
                run_id: ide_factory::RunId(1),
                base: CommitHash::new("a"),
                head: CommitHash::new("b"),
            }),
            Effect::App(AppEffect::WriteSpec {
                order,
                markdown: String::new(),
            }),
        ];
        assert!(!starts.iter().any(runs_while_quitting));
    }
}
