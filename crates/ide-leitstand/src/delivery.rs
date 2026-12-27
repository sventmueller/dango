//! What happened off the main thread, or later on it, for the Leitstand to take in by ids (E143), by what it is about:
//! an order's step, the logs of a folder, its repository, its setup, a draft, the books across projects, a session, or
//! the app and its clock.

use std::collections::BTreeSet;
use std::path::PathBuf;

use ide_core::explain::Explained;
use ide_factory::budget::DailyAccount;
use ide_factory::checks::Cause;
use ide_factory::fault::Fault;
use ide_factory::ids::{BranchName, ConfirmationHash};
use ide_factory::metrics::Metrics;
use ide_factory::options::Attachment;
use ide_factory::quota::QuotaBook;
use ide_factory::routing::Agent;
use ide_factory::workflow::rules::Confirmations;
use ide_factory::{Effect, InputKind, OperationId, OrderId, RestoreProblem};

use super::learned::Dates;
use super::not_run::NotRun;
use super::session_account::TakesOver;
use super::session_start::Ready;
use super::{diffs, store};
use crate::model::detail::ForgeAccess;
use crate::model::draft::Draft;
use crate::model::setup::{Setup, Trial};

pub(super) enum Delivery {
    /// An input for the factory of the folder.
    Input(PathBuf, Box<InputKind>),
    Logs(PathBuf, LogNews),
    Repository(PathBuf, RepositoryNews),
    Setup(PathBuf, SetupNews),
    /// The files of a draft were frozen for the order it starts as, or what keeps it back.
    DraftFrozen(Box<(PathBuf, Draft, OrderId, Frozen)>),
    Books(BookNews),
    Session(SessionNews),
    App(AppNews),
}

/// The frozen files of a draft, or what keeps it from starting, in words.
pub(super) type Frozen = Result<Vec<Attachment>, Vec<String>>;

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
    /// The figures of the order logs, computed on a lane.
    Figures(Box<Metrics>),
}

/// What an earlier run kept of a folder.
pub(super) struct Kept {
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
    /// The refs before a turn of the order, for the ref watch, or why they are unknown.
    Refs(OrderId, Result<ide_git::RefSnapshot, Cause>),
    /// The space the order worktrees take.
    Space(u64),
    /// An order's diff since its base, read for the diff `key` names, or why it was not.
    Diff {
        order: OrderId,
        key: String,
        read: Box<Result<diffs::Read, NotRun>>,
    },
    /// The preparation of an order's worktree with operation `op` ended, with what its factory hears of it.
    Prepared {
        order: OrderId,
        op: OperationId,
        input: Box<InputKind>,
    },
    /// Whether the folder can publish to its service, and the branch its remote's HEAD points at.
    Forge(ForgeAccess, Option<BranchName>),
}

/// About the setup a folder needs before its first order.
pub(super) enum SetupNews {
    /// What it offers, found on the disk lane.
    Found(Box<Setup>),
    /// The trial of the choices `key` ended.
    Tried(u64, Trial),
    /// The workflow file was written with the hash of its check commands, or what went wrong.
    Written(Result<ConfirmationHash, Explained>),
}

/// About the quotas and the daily account across projects.
pub(super) enum BookNews {
    /// The quotas, read from disk once.
    Quotas(Box<QuotaBook>),
    /// The daily account as the disk has it, or why it could not be read.
    Day(Box<Result<DailyAccount, Cause>>),
    /// The daily account could not be written.
    DayUnsaved,
    /// Time to read or write the daily account again.
    DayAgain,
    /// The sessions of this agent run with another account from now on.
    StartOver(Agent),
}

pub(super) enum SessionNews {
    /// A session's driver has something to take in.
    Flush(ide_session::SessionId),
    /// A session can be launched now that its program was looked for.
    Launch(Box<Ready>),
    /// The account that takes over in a session whose turn was refused, where one does.
    Switched(ide_session::SessionId, Option<Box<TakesOver>>),
}

pub(super) enum AppNews {
    Tick,
    /// Time to look for recurring orders that are due.
    Recurring,
    Settings,
    /// The login shell's environment is known, or waiting for it gave up.
    Environment,
    /// The Mac sleeps, or woke up.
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
