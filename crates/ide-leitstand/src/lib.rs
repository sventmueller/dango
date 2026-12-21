//! The Leitstand's runtime (docs/phase-13.md, B37a–B45a): one `ide_factory::Factory` per trusted project folder,
//! held by the app context, since orders belong to the folder and not to a window (E166). Every event becomes an
//! `Input` with both clocks; the step's log entries go to each order's log on the disk lane before any of its effects
//! run (E167), and the effects run on the app's lanes, their results coming back to the main thread by id (E142,
//! E143). Sessions run through one `ide_session::Registry` (E165). The Leitstand's views read and command it through the
//! functions in `api`, and show what `model` makes of it. The app is reached through its [`Host`] and [`Services`]
//! (E99).

mod api;
mod clock;
mod desk;
mod drafts;
mod effects;
mod freeze;
mod gates;
mod git;
mod host;
mod intake;
mod launching;
mod learning;
mod lifecycle;
mod main_thread;
mod manifest;
pub mod model;
pub mod models;
mod notices;
mod now;
mod own;
mod power;
mod publish;
mod rules;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod sessions;
mod setups;
mod siblings;
mod store;
mod test_services;
mod trial;
pub mod wire;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::{Explain, Explained};
use ide_core::lane::Lane;
use ide_core::settings::{Key, Sharing};
use ide_factory::workflow::UserDefaults;
use ide_factory::workflow::rules::Confirmations;
use ide_factory::{Effect, Factory, Input, InputKind, OrderId, Refusal, RestoreProblem, Step};

pub use api::{Command, ListenerId, review_files};
pub use drafts::{discard_draft, draft_context, draft_id, drafts, keep_file, save_draft, start_draft};
pub use host::{ForgeHost, Host, LoginHost, OwnAgentHost, Services, SleepHost, TrustHost, ViewsHost, WindowsHost};
pub use lifecycle::QuitWrite;
pub use main_thread::{MainBound, MainThread};
#[cfg(feature = "selftest")]
pub use selftest_probe::WakeLock;
pub use sessions::{Found, SessionAccess};
pub use trial::{choose_setup, confirm_setup, setup, try_setup};

/// The user's defaults for orders in every project (E183), kept on this Mac (E113).
pub const DEFAULTS: Key<UserDefaults> = Key::user("factoryDefaults", Sharing::PerMac, UserDefaults::default);

/// The orchestrator's git, one call after the other, so a ref snapshot never sees half of another order's change.
static GIT: Lane = Lane::with_start("ide-orders", 1, 256, ide_core::priority::utility);

/// How often running orders are looked at for their limits (E168).
const TICK: Duration = Duration::from_secs(1);

/// How many ticks pass between two readings of the workflow file, which a `git pull` may change (E190).
const RULES_EVERY: u64 = 10;

/// What happened off the main thread, or later on it, for the Leitstand to take in by ids (E143).
enum Delivery {
    /// An input for the factory of `root`.
    Input(PathBuf, Box<InputKind>),
    /// The log entries of a step were appended as `appended` says; the step's effects may run now, except those of
    /// orders whose entries are not on disk.
    Logged {
        root: PathBuf,
        effects: Vec<Effect>,
        appended: store::Appended,
    },
    /// What a folder needs to start: its order logs, confirmations and the dates of its recurring orders, read from
    /// disk, and the order ids its log folder holds.
    Loaded {
        root: PathBuf,
        logs: Vec<String>,
        confirmations: Confirmations,
        schedule: ide_factory::workflow::recurring::Schedule,
        taken: BTreeSet<OrderId>,
        drafts: Vec<crate::model::draft::Draft>,
    },
    /// The files of a draft were frozen for the order it starts as, or what keeps it back (E219).
    DraftFrozen(Box<(PathBuf, crate::model::draft::Draft, OrderId, drafts::Frozen)>),
    /// The daily account and the quotas across projects, read from disk once (E168, C65).
    Shared(Box<(ide_factory::budget::DailyAccount, ide_factory::quota::QuotaBook)>),
    /// The figures of the order logs of `root`, computed on a lane (E180).
    Metrics(PathBuf, Box<ide_factory::metrics::Metrics>),
    /// Time to look for recurring orders that are due (B47).
    Recurring,
    /// A session's driver has something to take in (E165).
    Flush(ide_session::SessionId),
    /// A session can be launched now that its program was looked for.
    Launch(Box<sessions::Ready>),
    /// The main repository's refs before a turn, for the ref watch (E173).
    Refs(PathBuf, OrderId, ide_git::RefSnapshot),
    /// The space the order worktrees of `root` take (R68).
    Space(PathBuf, u64),
    /// The hunks of an order's diff since its base (C55), read for the diff the key names.
    Sections(
        PathBuf,
        OrderId,
        String,
        Box<(Vec<crate::model::detail::Section>, Vec<api::ReviewFile>)>,
    ),
    /// The preparation of an order's worktree with operation `op` ended, with what its factory hears of it (E188).
    SetupEnded(PathBuf, OrderId, ide_factory::OperationId, Box<InputKind>),
    /// Whether the folder can publish to its service (E177).
    Forge(PathBuf, crate::model::detail::ForgeAccess, Option<String>),
    /// What the setup of `root` offers, found on the disk lane (E227).
    SetupFound(PathBuf, Box<crate::model::setup::Setup>),
    /// The trial of the setup choices `key` of `root` ended.
    Trial(PathBuf, u64, crate::model::setup::Trial),
    /// The workflow file of `root` was written with the hash of its check commands, or what went wrong.
    SetupWritten(PathBuf, Result<String, ide_core::explain::Explained>),
    Tick,
    Settings,
    /// The login shell's environment is known, or waiting for it gave up.
    Environment,
    /// The Mac sleeps, or woke up (E168).
    Sleep(bool),
}

/// What a view calls after each change of a folder's orders.
type Listener = Rc<dyn Fn(&Path)>;

/// A folder's factory with what the app keeps beside it.
struct Folder {
    factory: Factory,
    /// The folder of what the Leitstand keeps for it.
    project: PathBuf,
    confirmations: Confirmations,
    /// Raised after every step, for views that compare.
    revision: u64,
    /// The user commands the last step refused.
    refusals: Vec<Refusal>,
    /// What went wrong reading the logs at the start.
    problems: Vec<RestoreProblem>,
    work: effects::Work,
    worktree_bytes: u64,
    /// What the app last found of each path, for the sheet "Neuer Auftrag" (E58, E185).
    agents: BTreeMap<ide_factory::routing::Agent, ide_factory::routing::AgentStatus>,
    /// The hunks of each order's diff since its base, read on the git lane for partial acceptance (C55).
    sections: BTreeMap<OrderId, api::Sections>,
    /// The order ids the folder's log folder held when its factory started, readable or not.
    taken: BTreeSet<OrderId>,
    /// The drafts of orders, oldest first (E219).
    drafts: Vec<crate::model::draft::Draft>,
    /// The preparations of worktrees in flight, by order, with their operation and what stops their setup command.
    setups: BTreeMap<OrderId, (ide_factory::OperationId, ide_core::Cancel)>,
    /// The setup the folder needs before its first order, while its check commands are not confirmed (E227).
    setup: Option<crate::model::setup::Setup>,
    /// What the Leitstand learns from the folder's orders (B47).
    learned: learning::Learned,
    /// What the app last found of the folder's service for publishing (E177).
    forge: publish::Forge,
}

/// Every folder's factory, the sessions of their orders, and what holds across folders.
#[derive(Default)]
pub struct Leitstand {
    folders: Folders,
    /// Folders whose logs are being read.
    loading: RefCell<Vec<PathBuf>>,
    sessions: RefCell<sessions::Sessions>,
    shared: RefCell<lifecycle::Shared>,
    clock: clock::Clock,
    queue: RefCell<VecDeque<(PathBuf, InputKind)>>,
    draining: Cell<bool>,
    /// Steps whose log entries are on their way to disk; effects of later steps wait behind them.
    writing: Cell<usize>,
    listeners: RefCell<Vec<(ListenerId, Listener)>>,
    bridge: Bridge,
    intake: RefCell<intake::Intake>,
    /// The number of the last order id given out.
    last_order: Cell<u64>,
    /// The user's defaults as a client sent them, in place of the settings file (E294).
    sent_defaults: RefCell<Option<UserDefaults>>,
    #[cfg(feature = "selftest")]
    probe: selftest_probe::Probe,
}

/// Every folder's factory with what the app keeps beside it, by the folder's root.
#[derive(Default)]
struct Folders(RefCell<BTreeMap<PathBuf, Folder>>);

impl Folders {
    fn borrow(&self) -> std::cell::Ref<'_, BTreeMap<PathBuf, Folder>> {
        self.0.borrow()
    }

    fn borrow_mut(&self) -> std::cell::RefMut<'_, BTreeMap<PathBuf, Folder>> {
        self.0.borrow_mut()
    }
}

/// The Leitstand's way to the app: its host on the main thread, its services, and the jobs that wait for the login
/// shell's environment, oldest first.
#[derive(Default)]
struct Bridge {
    back: OnceCell<Back>,
    services: OnceCell<Arc<dyn Services>>,
    environment: RefCell<Vec<EnvironmentJob>>,
}

/// The way back from other threads to the app's host on the main thread (E142, E143): work the Leitstand starts
/// carries it instead of looking the host up when its answer arrives. The Leitstand keeps one for as long as the app
/// runs, so the last one never drops on another thread.
#[derive(Clone)]
pub struct Back(Arc<MainBound<Weak<dyn Host>>>);

impl Back {
    /// Has `delivery` taken in on the main thread when its turn comes.
    fn deliver(&self, delivery: Delivery) {
        let back = self.clone();
        ide_core::main_thread::main_soon(move || back.take(delivery));
    }

    fn deliver_after(&self, delay: Duration, delivery: Delivery) {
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

    /// Tells the Leitstand that the user's settings `names` were written, from any thread.
    pub fn settings_changed(&self, names: &[String]) {
        if names.iter().any(|name| name == DEFAULTS.declared().name) {
            self.deliver(Delivery::Settings);
        }
    }
}

impl Leitstand {
    /// Binds the Leitstand to the host that holds it and to the app's services, once, as the app starts. Its sessions
    /// are numbered after `last`, so a host that runs other sessions too tells them apart.
    pub fn bind(&self, host: Weak<dyn Host>, services: Arc<dyn Services>, last: u64, mtm: MainThread) {
        self.sessions.borrow_mut().numbered = last;
        let _ = self.bridge.back.set(Back(Arc::new(MainBound::new(host, mtm))));
        let _ = self.bridge.services.set(services);
        self.intake.borrow_mut().start_intake(&self.back());
    }

    /// The way back to the main thread for work that starts now.
    pub fn back(&self) -> Back {
        self.bridge.back()
    }

    fn take(&self, cx: &dyn Host, delivery: Delivery) {
        match delivery {
            Delivery::Input(root, kind) => match *kind {
                InputKind::Rules(rules) if !self.folders.rules_differ(&root, &rules) => {}
                InputKind::Rules(rules) => {
                    if !rules.services().is_empty() {
                        test_services::sweep_soon(self.bridge.services());
                    }
                    trial::rules_changed(self, &root, &rules);
                    self.input(cx, &root, InputKind::Rules(rules));
                }
                InputKind::Agents(agents) => {
                    if let Some(folder) = self.folders.borrow_mut().get_mut(&root) {
                        folder.agents.clone_from(&agents);
                    }
                    self.input(cx, &root, InputKind::Agents(agents));
                }
                kind => self.input(cx, &root, kind),
            },
            Delivery::Sections(root, order, key, read) => self.sections_read(&root, &order, key, *read),
            Delivery::SetupEnded(root, order, op, input) => self.setup_ended(cx, &root, &order, &op, *input),
            Delivery::Shared(shared) => self.shared_read(cx, *shared),
            Delivery::Forge(root, access, default) => self.forge_read(&root, access, default),
            Delivery::Logged {
                root,
                effects,
                appended,
            } => {
                self.writing.set(self.writing.get().saturating_sub(1));
                if let Some(folder) = self.folders.borrow_mut().get_mut(&root) {
                    for (order, next) in &appended.written {
                        folder.factory.logged(order, *next);
                    }
                }
                self.run_effects(cx, &root, effects, &appended);
            }
            Delivery::Loaded {
                root,
                logs,
                confirmations,
                schedule,
                taken,
                drafts,
            } => self.loaded(cx, root, &logs, confirmations, schedule, (taken, drafts)),
            Delivery::DraftFrozen(frozen) => drafts::draft_frozen(self, cx, *frozen),
            Delivery::SetupFound(root, setup) => trial::setup_found(self, &root, *setup),
            Delivery::Trial(root, key, trial) => trial::trial_ended(self, &root, key, trial),
            Delivery::SetupWritten(root, written) => trial::setup_written(self, &root, written),
            Delivery::Metrics(root, metrics) => self.metrics_arrived(cx, &root, *metrics),
            Delivery::Recurring => self.recurring_due(),
            Delivery::Flush(session) => self.flush(cx, session),
            Delivery::Launch(ready) => self.launch(cx, *ready),
            Delivery::Refs(root, order, snapshot) => {
                if let Some(folder) = self.folders.borrow_mut().get_mut(&root) {
                    folder.work.snapshots.insert(order, snapshot);
                }
            }
            Delivery::Space(root, bytes) => {
                if let Some(folder) = self.folders.borrow_mut().get_mut(&root) {
                    folder.worktree_bytes = bytes;
                }
                self.changed(&root);
            }
            Delivery::Tick => self.tick(cx),
            Delivery::Settings => self.reload_all_rules(),
            Delivery::Environment => self.bridge.environment_known(),
            Delivery::Sleep(asleep) => self.sleep(cx, asleep),
        }
    }

    /// Hands `kind` to the factory of `root`, after the inputs that wait already.
    fn input(&self, cx: &dyn Host, root: &Path, kind: InputKind) {
        self.queue.borrow_mut().push_back((root.to_path_buf(), kind));
        if self.draining.get() {
            return;
        }
        let _draining = FlagGuard::raise(&self.draining);
        loop {
            let next = self.queue.borrow_mut().pop_front();
            let Some((root, kind)) = next else { break };
            self.handle(cx, &root, kind);
        }
    }

    fn handle(&self, cx: &dyn Host, root: &Path, kind: InputKind) {
        if self.shared.borrow().quitting && !matches!(kind, InputKind::Quit) {
            return;
        }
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
            }
            step
        };
        let ended = learning::ended(&step.log);
        self.after(cx, root, step);
        self.folders.stop_setups(root);
        self.end_unwanted_starts(root);
        self.learn(root, &ended);
        self.changed(root);
        self.keep_ticking();
    }

    /// Writes the step's log entries, then runs its effects; effects of orders whose log could not be written do not
    /// run, and their orders hear of it (E167).
    fn after(&self, cx: &dyn Host, root: &Path, step: Step) {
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
            back.deliver(Delivery::Logged {
                root: root_for_job,
                effects: effects_for_job,
                appended,
            });
        });
        if queued.is_err() {
            self.writing.set(self.writing.get().saturating_sub(1));
            ide_core::diag::report("writing an order log", "the disk lane took no more work");
            self.run_effects(cx, root, effects, &unwritten);
        }
    }

    /// Runs a step's effects; once the app quits, only those that stop work or keep the books, and the others stay
    /// begun in the log for the restart to check (E167).
    fn run_effects(&self, cx: &dyn Host, root: &Path, effects: Vec<Effect>, appended: &store::Appended) {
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

    /// Tells the views of `root` that it changed.
    fn changed(&self, root: &Path) {
        let listeners: Vec<Listener> = self.listeners.borrow().iter().map(|(_, f)| f.clone()).collect();
        for listener in listeners {
            listener(root);
        }
    }

    /// Starts the ticks while an order runs or waits for a new day's budget (E168); they stop by themselves once none
    /// does.
    fn keep_ticking(&self) {
        if self.shared.borrow().ticking || !(self.folders.any_running() || self.folders.any_waits_for_day()) {
            return;
        }
        self.shared.borrow_mut().ticking = true;
        self.back().deliver_after(TICK, Delivery::Tick);
    }

    fn tick(&self, cx: &dyn Host) {
        let count = {
            let mut shared = self.shared.borrow_mut();
            shared.ticking = false;
            shared.ticks += 1;
            shared.ticks
        };
        if self.shared.borrow().quitting {
            return;
        }
        power::poll_battery(self, cx);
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
    fn broadcast(&self, cx: &dyn Host, kind: &InputKind) {
        for root in self.folders.roots() {
            self.input(cx, &root, kind.clone());
        }
    }
}

impl Bridge {
    /// The way back to the main thread for work that starts now.
    #[expect(
        clippy::expect_used,
        reason = "the app delegate binds the Leitstand at startup, before any window opens"
    )]
    fn back(&self) -> Back {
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
    fn services(&self) -> Arc<dyn Services> {
        self.services
            .get()
            .cloned()
            .expect("the app delegate binds the Leitstand before any window opens")
    }
}

impl Folders {
    /// Whether any order of any folder runs, which keeps the ticks going.
    fn any_running(&self) -> bool {
        self.borrow().values().any(|folder| {
            folder
                .factory
                .orders()
                .any(|o| !o.finished() && *o.condition() == ide_factory::Condition::Running)
        })
    }

    /// Whether an order of any folder waits for a new day, which only the ticks bring (E168).
    fn any_waits_for_day(&self) -> bool {
        self.borrow().values().any(|folder| folder.factory.waits_for_day())
    }

    fn roots(&self) -> Vec<PathBuf> {
        self.borrow().keys().cloned().collect()
    }
}

/// Whether `effect` still runs once the app quits: it stops work, lets the wake lock go or adds to the daily account,
/// and starts nothing the supervisor's shutdown would cut short.
fn runs_while_quitting(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::StopTurn { .. }
            | Effect::StopBackground { .. }
            | Effect::EndSession { .. }
            | Effect::StopGate { .. }
            | Effect::AddToDay { .. }
            | Effect::WakeLock { hold: false, .. }
    )
}

/// What waits on the main thread for the login shell's environment, in the order it came.
type EnvironmentJob = Box<dyn FnOnce(&'static [(String, String)])>;

impl Bridge {
    /// Runs `job` on the main thread with the login shell's environment once it is known, or with none after waiting
    /// for it in vain, after the jobs that wait already; no lane's worker is held while it waits, and the jobs queue
    /// their lane work in the order they came.
    fn with_environment(&self, job: impl FnOnce(&'static [(String, String)]) + 'static) {
        let mut waiting = self.environment.borrow_mut();
        let services = self.services();
        if waiting.is_empty()
            && let Some(login) = services.login()
        {
            drop(waiting);
            return job(login);
        }
        waiting.push(Box::new(job));
        if waiting.len() > 1 {
            return;
        }
        drop(waiting);
        let back = self.back();
        let started = spawn("order-environment", move || {
            let _ = services.wait_login(effects::ENVIRONMENT_WAIT);
            back.deliver(Delivery::Environment);
        });
        if let Err(why) = started {
            ide_core::diag::report("waiting for the login environment", why);
            self.environment_known();
        }
    }

    /// The login shell's environment is known, or waiting for it gave up: the jobs that waited run, oldest first.
    fn environment_known(&self) {
        let login = self.services().login().unwrap_or_default();
        let waiting = std::mem::take(&mut *self.environment.borrow_mut());
        for job in waiting {
            job(login);
        }
    }
}

/// Runs `f` on a new thread called `name`; the error says, in the user's words, why the thread did not start.
fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> Result<(), Explained> {
    ide_core::thread::detach(name, f).map_err(|unstarted| {
        Explained(splat_i18n::tf(
            "Konnte keinen Thread starten: {}",
            &[&unstarted.error.explain()],
        ))
    })
}

/// A flag that is up while the guard lives and back as it was once it drops, also when a panic unwinds past it.
#[must_use = "the flag is restored as soon as the guard drops"]
struct FlagGuard<'a>(&'a Cell<bool>, bool);

impl<'a> FlagGuard<'a> {
    fn raise(flag: &'a Cell<bool>) -> Self {
        Self(flag, flag.replace(true))
    }
}

impl Drop for FlagGuard<'_> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

/// What is shown for an order in lists of what runs: the question before quitting, the activity view.
fn order_name(title: &str) -> String {
    splat_i18n::tf("Auftrag „{}“", &[title])
}

#[cfg(test)]
mod tests {
    use ide_factory::SessionKey;

    use super::*;

    #[test]
    fn quitting_runs_only_what_stops_work_or_keeps_the_books() {
        let order = OrderId("o-1".into());
        let session = SessionKey("k".into());
        let stops = [
            Effect::StopTurn {
                order: order.clone(),
                session: session.clone(),
            },
            Effect::EndSession {
                order: order.clone(),
                session,
            },
            Effect::StopGate { order: order.clone() },
            Effect::WakeLock {
                hold: false,
                running: 0,
            },
        ];
        assert!(stops.iter().all(runs_while_quitting));
        let starts = [
            Effect::WakeLock { hold: true, running: 1 },
            Effect::SnapshotRefs { order: order.clone() },
            Effect::DiffNames {
                order: order.clone(),
                run_id: ide_factory::RunId(1),
                base: "a".into(),
                head: "b".into(),
            },
            Effect::WriteSpec {
                order,
                markdown: String::new(),
            },
        ];
        assert!(!starts.iter().any(runs_while_quitting));
    }
}
