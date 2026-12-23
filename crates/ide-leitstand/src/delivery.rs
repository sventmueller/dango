//! What happened off the main thread, or later on it, for the Leitstand to take in by ids (E143), by what it is about:
//! an order's step, the logs of a folder, its repository, its setup, a draft, the books across projects, a session, or
//! the app and its clock.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ide_core::explain::Explained;
use ide_factory::budget::DailyAccount;
use ide_factory::checks::Cause;
use ide_factory::fault::Fault;
use ide_factory::metrics::Metrics;
use ide_factory::quota::QuotaBook;
use ide_factory::workflow::rules::Confirmations;
use ide_factory::{Effect, InputKind, OperationId, OrderId, RestoreProblem};

use super::learning::Dates;
use super::not_run::NotRun;
use super::{Leitstand, day, diffs, drafts, sessions, store, test_services, trial};
use crate::Host;
use crate::model::detail::ForgeAccess;
use crate::model::draft::Draft;
use crate::model::setup::{Setup, Trial};

pub(super) enum Delivery {
    /// An input for the factory of the folder.
    Input(PathBuf, Box<InputKind>),
    Logs(PathBuf, LogNews),
    Repository(PathBuf, RepositoryNews),
    Setup(PathBuf, SetupNews),
    /// The files of a draft were frozen for the order it starts as, or what keeps it back (E219).
    DraftFrozen(Box<(PathBuf, Draft, OrderId, drafts::Frozen)>),
    Books(BookNews),
    Session(SessionNews),
    App(AppNews),
}

/// About the order logs of a folder and what is kept beside them.
pub(super) enum LogNews {
    /// What the folder needs to start was read.
    Read(Box<Kept>),
    /// The log entries of a step were appended as `appended` says; the step's effects may run now, except those of
    /// orders whose entries are not on disk.
    Written {
        effects: Vec<Effect>,
        appended: store::Appended,
    },
    /// The figures of the order logs, computed on a lane (E180).
    Figures(Box<Metrics>),
}

/// What an earlier run kept of a folder.
pub(super) struct Kept {
    /// The texts of the order logs.
    pub(super) logs: Vec<String>,
    /// The logs and the files beside them that could not be read.
    pub(super) problems: Vec<RestoreProblem>,
    pub(super) confirmations: Confirmations,
    pub(super) dates: Dates,
    /// The order ids the log folder holds.
    pub(super) taken: BTreeSet<OrderId>,
    pub(super) drafts: Vec<Draft>,
    /// What tells the folder's repository apart from others.
    pub(super) repository: PathBuf,
}

/// About a folder's repository, its worktrees and the service its remote is on.
pub(super) enum RepositoryNews {
    /// The refs before a turn of the order, for the ref watch (E173), or why they are unknown.
    Refs(OrderId, Result<ide_git::RefSnapshot, Cause>),
    /// The space the order worktrees take (R68).
    Space(u64),
    /// An order's diff since its base (C55), read for the diff `key` names, or why it was not.
    Diff {
        order: OrderId,
        key: String,
        read: Box<Result<diffs::Read, NotRun>>,
    },
    /// The preparation of an order's worktree with operation `op` ended, with what its factory hears of it (E188).
    Prepared {
        order: OrderId,
        op: OperationId,
        input: Box<InputKind>,
    },
    /// Whether the folder can publish to its service (E177), and the branch its remote's HEAD points at.
    Forge(ForgeAccess, Option<String>),
}

/// About the setup a folder needs before its first order (E227).
pub(super) enum SetupNews {
    /// What it offers, found on the disk lane.
    Found(Box<Setup>),
    /// The trial of the choices `key` ended.
    Tried(u64, Trial),
    /// The workflow file was written with the hash of its check commands, or what went wrong.
    Written(Result<String, Explained>),
}

/// About the quotas and the daily account across projects.
pub(super) enum BookNews {
    /// The quotas, read from disk once (C65).
    Quotas(Box<QuotaBook>),
    /// The daily account as the disk has it (E168), or why it could not be read.
    Day(Box<Result<DailyAccount, Cause>>),
    /// The daily account could not be written.
    DayUnsaved,
    /// Time to read or write the daily account again.
    DayAgain,
}

pub(super) enum SessionNews {
    /// A session's driver has something to take in (E165).
    Flush(ide_session::SessionId),
    /// A session can be launched now that its program was looked for.
    Launch(Box<sessions::Ready>),
}

pub(super) enum AppNews {
    Tick,
    /// Time to look for recurring orders that are due (B47).
    Recurring,
    Settings,
    /// The login shell's environment is known, or waiting for it gave up.
    Environment,
    /// The Mac sleeps, or woke up (E168).
    Sleep(bool),
}

impl Delivery {
    /// Why the work it answers for has no result.
    pub(super) fn fault(&self) -> Option<Fault> {
        use ide_factory::checks::Faulty;
        match self {
            Delivery::Input(_, input) => input.fault(),
            Delivery::Repository(_, RepositoryNews::Refs(_, Err(cause))) => Some(cause.fault()),
            Delivery::Repository(_, RepositoryNews::Diff { read, .. }) => {
                read.as_ref().as_ref().err().map(Faulty::fault)
            }
            _ => None,
        }
    }
}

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
                BookNews::Day(read) => day::day_read(self, cx, *read),
                BookNews::DayUnsaved => day::try_later(self),
                BookNews::DayAgain => day::try_again(self),
            },
            Delivery::Session(SessionNews::Flush(session)) => self.flush(cx, session),
            Delivery::Session(SessionNews::Launch(ready)) => self.launch(cx, *ready),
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
            RepositoryNews::Diff { order, key, read } => diffs::diff_read(self, root, &order, &key, *read),
            RepositoryNews::Prepared { order, op, input } => self.setup_ended(cx, root, &order, &op, *input),
            RepositoryNews::Forge(access, default) => self.forge_read(root, access, default),
        }
    }
}
