//! The Leitstand's runtime (docs/phase-13.md, B37a–B45a): one `ide_factory::Factory` per trusted project folder,
//! held by the app context, since orders belong to the folder and not to a window (E166). Every event becomes an
//! `Input` with both clocks; the step's log entries go to each order's log on the disk lane before any of its effects
//! run (E167), and the effects run on the app's lanes, their results coming back to the main thread by id (E142,
//! E143). Sessions run through one `ide_session::Registry` (E165). The Leitstand's views read and command it through the
//! functions in `api`, and show what `model` makes of it. The app is reached through its [`Host`] and [`Services`]
//! (E99).

mod api;
mod clock;
mod day;
mod delivery;
mod desk;
mod diffs;
pub mod direct;
mod drafts;
mod effects;
mod freeze;
mod gates;
mod git;
mod host;
mod inbox;
mod intake;
mod lanes;
mod launching;
mod learning;
mod lifecycle;
mod listeners;
mod main_thread;
mod manifest;
pub mod models;
mod not_run;
mod notices;
mod now;
mod owed;
mod own_agent;
mod power;
#[cfg(feature = "selftest")]
pub mod probe;
mod publish;
mod retry;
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
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Weak;
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::{Explain, Explained};
use ide_core::settings::{Key, Sharing};
use ide_factory::workflow::UserDefaults;
use ide_factory::workflow::rules::Confirmations;
use ide_factory::{Effect, Factory, Input, InputKind, OrderId, Refusal, RestoreProblem, Step};

use delivery::{AppNews, Delivery, LogNews};

pub use api::Command;
pub use diffs::review_files;
pub use drafts::{discard_draft, draft_context, draft_id, drafts, keep_file, save_draft, start_draft};
pub use host::{ForgeHost, Host, LoginHost, OwnAgentHost, Services, SleepHost, TrustHost, ViewsHost, WindowsHost};
pub use ide_leitstand_model as model;
pub use lifecycle::QuitWrite;
pub use listeners::ListenerId;
pub use main_thread::{MainBound, MainThread};
pub use sessions::{Found, SessionAccess};
pub use trial::{choose_setup, confirm_setup, setup, try_setup};

/// The user's defaults for orders in every project (E183), kept on this Mac (E113).
pub const DEFAULTS: Key<UserDefaults> = Key::user("factoryDefaults", Sharing::PerMac, UserDefaults::default);

/// How often running orders are looked at for their limits (E168).
const TICK: Duration = Duration::from_secs(1);

/// How many ticks pass between two readings of the workflow file, which a `git pull` may change (E190).
const RULES_EVERY: u64 = 10;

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
    /// Each order's diff since its base, read on the git lane for partial acceptance (C55).
    diffs: diffs::Diffs,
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
    inbox: inbox::Inbox,
    /// Steps whose log entries are on their way to disk; effects of later steps wait behind them.
    writing: Cell<usize>,
    listeners: listeners::Listeners,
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
    /// The git of every folder's orders.
    git: lanes::Lanes,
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
            self.deliver(Delivery::App(AppNews::Settings));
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

    /// Hands `kind` to the factory of `root`, after the inputs that wait already.
    fn input(&self, cx: &dyn Host, root: &Path, kind: InputKind) {
        self.inbox
            .put(root.to_path_buf(), kind, |root, kind| self.handle(cx, &root, kind));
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
        self.listeners.tell(root);
    }

    /// Starts the ticks while an order runs or waits for a new day's budget (E168); they stop by themselves once none
    /// does.
    fn keep_ticking(&self) {
        if self.shared.borrow().ticking || !(self.folders.any_running() || self.folders.any_waits_for_day()) {
            return;
        }
        self.shared.borrow_mut().ticking = true;
        self.back().deliver_after(TICK, Delivery::App(AppNews::Tick));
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
            back.deliver(Delivery::App(AppNews::Environment));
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
