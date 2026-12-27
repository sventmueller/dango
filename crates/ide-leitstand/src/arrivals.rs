//! Taking in what a delivery brings on the main thread, each by what it is about.

use std::path::{Path, PathBuf};

use ide_factory::InputKind;

use super::delivery::{AppNews, BookNews, Delivery, LogNews, RepositoryNews, SessionNews, SetupNews};
use super::{Leitstand, accounts, day_keeping, diff_reads, drafts, test_services, trial};
use crate::Host;

impl Leitstand {
    pub(super) fn take(&self, cx: &dyn Host, delivery: Delivery) {
        match delivery {
            Delivery::Input(root, kind) => self.take_input(cx, &root, *kind),
            Delivery::Logs(root, news) => self.take_logs(cx, root, news),
            Delivery::Repository(root, news) => self.take_repository(cx, &root, news),
            Delivery::Setup(root, news) => match news {
                SetupNews::Found(setup) => trial::setup_found(self, &root, *setup),
                SetupNews::Tried(key, trial) => trial::trial_ended(self, &root, key, trial),
                SetupNews::Written(written) => trial::setup_written(self, &root, written),
            },
            Delivery::DraftFrozen(frozen) => drafts::draft_frozen(self, cx, *frozen),
            Delivery::Books(news) => match news {
                BookNews::Quotas(quotas) => self.quotas_read(cx, *quotas),
                BookNews::Day(read) => day_keeping::day_read(self, cx, *read),
                BookNews::DayUnsaved => day_keeping::try_later(self),
                BookNews::DayAgain => day_keeping::try_again(self),
                BookNews::StartOver(agent) => accounts::start_over(self, cx, &agent),
            },
            Delivery::Session(SessionNews::Flush(session)) => self.flush(cx, session),
            Delivery::Session(SessionNews::Launch(ready)) => self.launch(cx, *ready),
            Delivery::Session(SessionNews::Switched(session, next)) => {
                self.switched(cx, session, next.map(|next| *next))
            }
            Delivery::App(news) => match news {
                AppNews::Tick => self.tick(cx),
                AppNews::Recurring => self.recurring_due(),
                AppNews::Settings => self.reload_all_rules(),
                AppNews::Environment => self.bridge.environment_known(),
                AppNews::Sleep(asleep) => self.sleep(cx, asleep),
            },
        }
    }

    fn take_input(&self, cx: &dyn Host, root: &Path, kind: InputKind) {
        match &kind {
            InputKind::Rules(rules) if !self.folders.rules_differ(root, rules) => return,
            InputKind::Rules(rules) => {
                if !rules.services().is_empty() {
                    test_services::sweep_soon(self.bridge.services());
                }
                trial::rules_changed(self, root, rules);
            }
            InputKind::Agents(agents) => {
                if let Some(folder) = self.folders.borrow_mut().get_mut(root) {
                    folder.agents.clone_from(agents);
                }
            }
            _ => {}
        }
        self.input(cx, root, kind);
    }

    fn take_logs(&self, cx: &dyn Host, root: PathBuf, news: LogNews) {
        match news {
            LogNews::Read(kept) => self.loaded(cx, root, *kept),
            LogNews::Written { effects, appended } => {
                self.writing.set(self.writing.get().saturating_sub(1));
                if let Some(folder) = self.folders.borrow_mut().get_mut(&root) {
                    for (order, next) in &appended.written {
                        folder.factory.logged(order, *next);
                    }
                }
                self.run_effects(cx, &root, effects, &appended);
            }
            LogNews::Figures(metrics) => self.metrics_arrived(cx, &root, *metrics),
        }
    }

    fn take_repository(&self, cx: &dyn Host, root: &Path, news: RepositoryNews) {
        match news {
            RepositoryNews::Refs(order, snapshot) => {
                if let Some(folder) = self.folders.borrow_mut().get_mut(root) {
                    folder.work.snapshots.insert(order, snapshot);
                }
            }
            RepositoryNews::Space(bytes) => {
                if let Some(folder) = self.folders.borrow_mut().get_mut(root) {
                    folder.worktree_bytes = bytes;
                }
                self.changed(root);
            }
            RepositoryNews::Diff { order, key, read } => diff_reads::diff_read(self, root, &order, &key, *read),
            RepositoryNews::Prepared { order, op, input } => self.setup_ended(cx, root, &order, &op, *input),
            RepositoryNews::Forge(access, default) => self.forge_read(root, access, default),
        }
    }
}
