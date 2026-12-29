//! What the Leitstand holds: every folder's factory with what is kept beside it, the sessions, and its way to the app and
//! back to the main thread (E142, E143).

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Weak;
use std::sync::Arc;
use std::time::Duration;

use ide_core::Cancel;
use ide_factory::checks::Cause;
use ide_factory::workflow::UserDefaults;
use ide_factory::workflow::rules::Confirmations;
use ide_factory::{Factory, OrderId, Refusal, RestoreProblem};

use super::clock::Clock;
use super::delivery::Delivery;
use super::diffs::Diffs;
use super::forge::Forge;
use super::inbox::Inbox;
use super::issue_reads::Intake;
use super::lanes::Lanes;
use super::learned::Learned;
use super::listeners::Listeners;
use super::open_desk::Desk;
use super::session_links::Sessions;
use super::shared::Shared;
use crate::{MainBound, MainThread, Services, SleepHost, ViewsHost, WindowsHost};

/// What the Leitstand needs of the app on the main thread.
pub trait Host: WindowsHost + ViewsHost + SleepHost {
    fn leitstand(&self) -> &Leitstand;
}

/// A folder's factory with what the app keeps beside it.
pub(super) struct Folder {
    pub(super) factory: Factory,
    /// The folder of what the Leitstand keeps for it.
    pub(super) project: PathBuf,
    pub(super) confirmations: Confirmations,
    /// Raised after every step, for views that compare.
    pub(super) revision: u64,
    /// What was refused since the user's last command.
    pub(super) refusals: Vec<Refusal>,
    /// What went wrong reading the logs at the start.
    pub(super) problems: Vec<RestoreProblem>,
    pub(super) work: Work,
    pub(super) worktree_bytes: u64,
    /// What the app last found of each path, for the sheet "Neuer Auftrag".
    pub(super) agents: BTreeMap<ide_factory::routing::Agent, ide_factory::routing::AgentStatus>,
    /// Each order's diff since its base, read on the git lane for partial acceptance.
    pub(super) diffs: Diffs,
    /// The order ids the folder's log folder held when its factory started, readable or not.
    pub(super) taken: BTreeSet<OrderId>,
    /// The drafts of orders, oldest first.
    pub(super) drafts: Vec<crate::model::draft::Draft>,
    /// The preparations of worktrees in flight, by order, with their operation and what stops their setup command.
    pub(super) setups: BTreeMap<OrderId, (ide_factory::OperationId, Cancel)>,
    /// The setup the folder needs before its first order, while its check commands are not confirmed.
    pub(super) setup: Option<crate::model::setup::Setup>,
    pub(super) learned: Learned,
    /// What the app last found of the folder's service for publishing.
    pub(super) forge: Forge,
}

#[cfg(test)]
impl Folder {
    /// A folder without orders, which keeps its files in `project`.
    pub(super) fn empty(project: PathBuf) -> Folder {
        Folder {
            factory: Factory::new(Default::default(), Default::default()),
            project,
            confirmations: Confirmations::default(),
            revision: 0,
            refusals: Vec::new(),
            problems: Vec::new(),
            work: Work::default(),
            worktree_bytes: 0,
            agents: BTreeMap::new(),
            diffs: Diffs::default(),
            taken: BTreeSet::new(),
            drafts: Vec::new(),
            setups: BTreeMap::new(),
            setup: None,
            learned: Learned::new(super::learned::Dates::Unknown),
            forge: Forge::default(),
        }
    }
}

/// What runs for a folder's orders besides their factory.
#[derive(Default)]
pub(super) struct Work {
    /// The main repository's refs before each order's running turn.
    pub(super) snapshots: BTreeMap<OrderId, Result<ide_git::RefSnapshot, Cause>>,
    pub(super) gates: BTreeMap<OrderId, Cancel>,
    /// Where each order's builder asks for checks during its turn.
    pub(super) desks: BTreeMap<OrderId, Desk>,
    /// The number of the last run of a gate or setup command, for its own folder.
    pub(super) runs: u64,
}

/// Every folder's factory, the sessions of their orders, and what holds across folders.
#[derive(Default)]
pub struct Leitstand {
    pub(super) folders: Folders,
    /// Folders whose logs are being read.
    pub(super) loading: RefCell<Vec<PathBuf>>,
    pub(super) sessions: RefCell<Sessions>,
    pub(super) shared: RefCell<Shared>,
    pub(super) clock: Clock,
    pub(super) inbox: Inbox,
    /// Steps whose log entries are on their way to disk; effects of later steps wait behind them.
    pub(super) writing: Cell<usize>,
    pub(super) listeners: Listeners,
    pub(super) bridge: Bridge,
    pub(super) intake: RefCell<Intake>,
    pub(super) last_order: Cell<u64>,
    /// Automations' orders on their way to their factory through the git lane.
    pub(super) arriving: RefCell<BTreeMap<OrderId, Arriving>>,
    /// The user's defaults as a client sent them, in place of the settings file.
    pub(super) sent_defaults: RefCell<Option<UserDefaults>>,
    #[cfg(feature = "selftest")]
    pub(super) probe: super::selftest_probe::Probe,
}

/// An order of an automation or another server on its way to the factory of `root`.
pub(super) struct Arriving {
    pub(super) root: PathBuf,
    pub(super) title: String,
    pub(super) automation: Option<String>,
    pub(super) elsewhere: Option<Box<ide_factory::options::Elsewhere>>,
}

/// Every folder's factory with what the app keeps beside it, by the folder's root.
#[derive(Default)]
pub(super) struct Folders(RefCell<BTreeMap<PathBuf, Folder>>);

impl Folders {
    pub(super) fn borrow(&self) -> std::cell::Ref<'_, BTreeMap<PathBuf, Folder>> {
        self.0.borrow()
    }

    pub(super) fn borrow_mut(&self) -> std::cell::RefMut<'_, BTreeMap<PathBuf, Folder>> {
        self.0.borrow_mut()
    }

    /// Whether any order of any folder runs, which keeps the ticks going.
    pub(super) fn any_running(&self) -> bool {
        self.borrow().values().any(|folder| {
            folder
                .factory
                .orders()
                .any(|o| !o.finished() && *o.condition() == ide_factory::Condition::Running)
        })
    }

    /// Whether an order of any folder waits for a new day, which only the ticks bring.
    pub(super) fn any_waits_for_day(&self) -> bool {
        self.borrow().values().any(|folder| folder.factory.waits_for_day())
    }

    pub(super) fn roots(&self) -> Vec<PathBuf> {
        self.borrow().keys().cloned().collect()
    }
}

/// The Leitstand's way to the app: its host on the main thread, its services, and the jobs that wait for the login
/// shell's environment, oldest first.
#[derive(Default)]
pub(super) struct Bridge {
    pub(super) back: OnceCell<Back>,
    pub(super) services: OnceCell<Arc<dyn Services>>,
    pub(super) environment: RefCell<Vec<EnvironmentJob>>,
    pub(super) git: Lanes,
}

/// What waits on the main thread for the login shell's environment, in the order it came.
pub(super) type EnvironmentJob = Box<dyn FnOnce(&'static [(String, String)])>;

/// The way back from other threads to the app's host on the main thread: work the Leitstand starts carries it instead
/// of looking the host up when its answer arrives. The Leitstand keeps one for as long as the app runs, so the last one
/// never drops on another thread.
#[derive(Clone)]
pub struct Back(pub(super) Arc<MainBound<Weak<dyn Host>>>);

impl Back {
    /// Has `delivery` taken in on the main thread when its turn comes.
    pub(super) fn deliver(&self, delivery: Delivery) {
        let back = self.clone();
        ide_core::main_thread::main_soon(move || back.take(delivery));
    }

    pub(super) fn deliver_after(&self, delay: Duration, delivery: Delivery) {
        let back = self.clone();
        ide_core::main_thread::main_after(delay, move || back.take(delivery));
    }

    fn take(&self, delivery: Delivery) {
        let Some(mtm) = MainThread::new() else { return };
        if let Some(cx) = self.0.get(mtm).upgrade() {
            cx.leitstand().take(&*cx, delivery);
        }
    }

    /// Runs `f` with the app's host, on the main thread and while the app runs.
    pub fn with<R>(&self, f: impl FnOnce(&dyn Host) -> R) -> Option<R> {
        let mtm = MainThread::new()?;
        let cx = self.0.get(mtm).upgrade()?;
        Some(f(&*cx))
    }
}

impl Leitstand {
    /// The way back to the main thread for work that starts now.
    pub fn back(&self) -> Back {
        self.bridge.back()
    }
}

impl Bridge {
    /// The way back to the main thread for work that starts now.
    #[expect(
        clippy::expect_used,
        reason = "the app delegate binds the Leitstand at startup, before any window opens"
    )]
    pub(super) fn back(&self) -> Back {
        self.back
            .get()
            .cloned()
            .expect("the app delegate binds the Leitstand before any window opens")
    }

    /// The app's services, for work on any thread.
    #[expect(
        clippy::expect_used,
        reason = "the app delegate binds the Leitstand at startup, before any window opens"
    )]
    pub(super) fn services(&self) -> Arc<dyn Services> {
        self.services
            .get()
            .cloned()
            .expect("the app delegate binds the Leitstand before any window opens")
    }
}
