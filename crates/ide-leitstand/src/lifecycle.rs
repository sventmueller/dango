//! When a folder's factory starts, what it hears of its windows, and how the app's end, sleep and quotas reach every
//! factory (E166, E167, E168): a factory starts when a window of a trusted folder opens or the user trusts it, from
//! the order logs of earlier runs; it stays when the folder's last window closes, and its orders pause then; quitting
//! pauses every running order with "app ended" before the supervisor ends their processes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Weak;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use ide_factory::quota::{QuotaBook, QuotaObservation};
use ide_factory::routing::{Agent, AgentStatus, Readiness};
use ide_factory::workflow::UserDefaults;
use ide_factory::workflow::rules::{Confirmations, Rules};
use ide_factory::{Factory, InputKind, OrderId, Restored, Stamp};

use super::delivery::{BookNews, Delivery, Kept, LogNews};
use super::environment::{ENVIRONMENT_WAIT, unknown};
use super::learned::Learned;
use super::shared::Shared;
use super::state::{Folder, Work};
use super::{Back, Leitstand, day_keeping, store, threads, wake_lock};
use crate::model::faults::{self, Stopped};
use crate::{Host, MainBound, MainThread, Services};

/// How long quitting waits for the last log entries to reach the disk.
const QUIT_WRITE: Duration = Duration::from_secs(2);

/// What quitting waits for: the log entries that pause the running orders.
pub struct QuitWrite(Option<mpsc::Receiver<()>>);

impl QuitWrite {
    /// Waits until the entries are on disk, or a little while.
    pub fn wait(self) {
        if let Some(written) = self.0
            && let Err(error) = written.recv_timeout(QUIT_WRITE)
        {
            ide_core::diag::report("writing the last entries of the order logs before quitting", error);
        }
    }
}

impl Leitstand {
    /// Binds the Leitstand to the host that holds it and to the app's services, once, as the app starts. Its sessions
    /// are numbered after `last`, so a host that runs other sessions too tells them apart.
    pub fn bind(&self, host: Weak<dyn Host>, services: Arc<dyn Services>, last: u64, mtm: MainThread) {
        self.sessions.borrow_mut().numbered = last;
        let bound = self.bridge.back.set(Back(Arc::new(MainBound::new(host, mtm)))).is_ok();
        if !(bound && self.bridge.services.set(services).is_ok()) {
            ide_core::diag::report("binding the Leitstand to its app", "it is bound already");
        }
        self.intake.borrow_mut().start_intake(&self.back());
    }

    /// A window of the trusted folder `root` shows it now: its factory starts, or hears that it has a window.
    pub fn attached(&self, cx: &dyn Host, root: &Path) {
        self.open_folder(cx, root);
    }

    /// The user trusts `root` now: its factory starts if a window shows it.
    pub fn trust_changed(&self, cx: &dyn Host, root: &Path) {
        if cx.shows(root) && self.bridge.services().is_trusted(root) {
            self.open_folder(cx, root);
        }
    }

    /// A window lets its folder `root` go, closing or showing another; unless `shown_elsewhere`, another window shows
    /// the folder, its orders pause.
    pub fn folder_closed(&self, cx: &dyn Host, root: &Path, shown_elsewhere: bool) {
        if !self.folders.borrow().contains_key(root) || shown_elsewhere {
            return;
        }
        self.input(cx, root, InputKind::Windows(false));
    }

    /// The names of the running orders of `root`, which would pause if it lost a window: none when
    /// `shown_elsewhere`, another window shows the folder.
    pub fn would_pause(&self, root: &Path, shown_elsewhere: bool) -> Vec<String> {
        if shown_elsewhere {
            return Vec::new();
        }
        self.running_in(root)
    }

    /// Starts the factory of `root` from its logs, or tells the running one that it has a window again.
    fn open_folder(&self, cx: &dyn Host, root: &Path) {
        if self.folders.borrow().contains_key(root) {
            self.input(cx, root, InputKind::Windows(true));
            return;
        }
        if self.loading.borrow().iter().any(|r| r == root) {
            return;
        }
        self.loading.borrow_mut().push(root.to_path_buf());
        if self.shared.borrow_mut().read_quotas(&self.back()) {
            day_keeping::read_day(self, false);
        }
        wake_lock::watch_sleep(self, cx);
        let project = store::project(&store::base(), root);
        let (root, loading) = (root.to_path_buf(), root.to_path_buf());
        let (back, wall) = (self.back(), self.clock.now().wall);
        let queued = ide_core::lane::DISK.try_run(move || {
            let kept = kept(&root, &project, wall);
            back.deliver(Delivery::Logs(root, LogNews::Read(Box::new(kept))));
        });
        if queued.is_err() {
            // The next window of the folder tries again.
            self.loading.borrow_mut().retain(|r| *r != loading);
            ide_core::diag::report("reading the order logs", "the disk lane took no more work");
        }
    }

    /// The quotas were read: what was observed since stays, and every folder hears of them.
    pub(super) fn quotas_read(&self, cx: &dyn Host, mut quotas: QuotaBook) {
        let observations = {
            let mut shared = self.shared.borrow_mut();
            for observation in shared.quotas.observations() {
                quotas.observe(observation.clone());
            }
            shared.quotas = quotas;
            let observations: Vec<QuotaObservation> = shared.quotas.observations().cloned().collect();
            observations
        };
        for observation in observations {
            self.broadcast(cx, &InputKind::Quota(observation));
        }
    }

    /// What was kept of `root` was read: its factory comes back as the logs say, running orders paused.
    pub(super) fn loaded(&self, cx: &dyn Host, root: PathBuf, kept: Kept) {
        self.loading.borrow_mut().retain(|r| *r != root);
        if self.folders.borrow().contains_key(&root) || self.shared.borrow().quitting {
            return;
        }
        self.bridge.git.found(&root, kept.repository);
        let restored = restored(&self.defaults(), &kept.confirmations, &kept.logs, self.clock.now());
        let mut problems = restored.problems;
        problems.extend(kept.problems);
        let project = store::project(&store::base(), &root);
        self.folders.borrow_mut().insert(
            root.clone(),
            Folder {
                factory: restored.factory,
                project,
                confirmations: kept.confirmations,
                revision: 0,
                refusals: Vec::new(),
                problems,
                work: Work::default(),
                worktree_bytes: 0,
                agents: BTreeMap::new(),
                diffs: super::diffs::Diffs::default(),
                taken: kept.taken,
                drafts: kept.drafts,
                setups: BTreeMap::new(),
                setup: None,
                learned: Learned::new(kept.dates),
                forge: super::forge::Forge::default(),
            },
        );
        self.after(cx, &root, restored.step);
        self.refresh_metrics(&root);
        self.shared.borrow_mut().keep_recurring(&self.back());
        let (day, quotas) = {
            let mut shared = self.shared.borrow_mut();
            shared.day.roll(self.clock.now().wall);
            (
                shared.day.known(),
                shared.quotas.observations().cloned().collect::<Vec<_>>(),
            )
        };
        self.input(cx, &root, InputKind::Day(day));
        for observation in quotas {
            self.input(cx, &root, InputKind::Quota(observation));
        }
        if let Some(battery) = wake_lock::battery(self) {
            self.input(cx, &root, InputKind::Battery(battery));
        }
        self.read_agents(&root);
        self.reload_rules(&root);
        self.changed(&root);
    }

    /// Looks for the paths an order can take and hands what it found to the factory of `root`.
    fn read_agents(&self, root: &Path) {
        let root = root.to_path_buf();
        let back = self.back();
        #[cfg(feature = "selftest")]
        if let Some(agents) = self.probe.agents() {
            return back.deliver(Delivery::Input(root, Box::new(InputKind::Agents(agents))));
        }
        let services = self.bridge.services();
        let started = threads::spawn("order-agents", move || {
            let login = services.wait_login(ENVIRONMENT_WAIT);
            // Without the shell's PATH nobody can tell whether an agent is installed.
            let missing = match login {
                Some(_) => Readiness::NotInstalled,
                None => Readiness::StartFailed(faults::words(&Stopped::NoLogin.fault())),
            };
            let login = login.unwrap_or_else(unknown);
            let path = ide_process::tool::var(login, "PATH");
            let status = |agent: &Agent, found: bool| {
                let mut status = AgentStatus::ready(agent);
                if !found {
                    status.readiness.clone_from(&missing);
                }
                status
            };
            let mut agents: BTreeMap<Agent, AgentStatus> = [
                (Agent::Claude, ide_session::prepare::find_claude(login).is_some()),
                (Agent::Codex, ide_process::tool::which("codex", path).is_some()),
            ]
            .into_iter()
            .map(|(agent, found)| {
                let status = status(&agent, found);
                (agent, status)
            })
            .collect();
            agents.insert(Agent::Own, super::own_agent::status(&*services));
            back.deliver(Delivery::Input(root, Box::new(InputKind::Agents(agents))));
        });
        if let Err(why) = started {
            ide_core::diag::report("looking for agents", why);
        }
    }

    /// The app quits: every running order pauses with "app ended", which is on its way to disk before the
    /// supervisor ends the processes; then every session stops. What to wait for before the supervisor ends.
    pub fn quit(&self, cx: &dyn Host) -> QuitWrite {
        self.shared.borrow_mut().quitting = true;
        self.broadcast(cx, &InputKind::Quit);
        self.sessions.borrow_mut().stop_all();
        self.folders.end_desks();
        let roots = self.folders.roots();
        for root in &roots {
            wake_lock::hold(self, root, false, 0);
        }
        let (sent, written) = mpsc::sync_channel(1);
        let queued = ide_core::lane::DISK.try_run(move || {
            // Nobody takes it once quitting waited long enough.
            let _ = sent.send(());
        });
        QuitWrite(queued.is_ok().then_some(written))
    }

    /// The Mac goes to sleep or woke up.
    pub(super) fn sleep(&self, cx: &dyn Host, asleep: bool) {
        self.broadcast(cx, if asleep { &InputKind::Sleep } else { &InputKind::Wake });
    }

    /// Keeps a quota observation across projects and hands it to every folder.
    pub(super) fn observe_quota(&self, cx: &dyn Host, observation: QuotaObservation) {
        let book = {
            let mut shared = self.shared.borrow_mut();
            shared.quotas.observe(observation.clone());
            shared.quotas.clone()
        };
        let queued = ide_core::lane::DISK.try_run(move || store::save_quotas(&store::base(), &book));
        if queued.is_err() {
            ide_core::diag::report("keeping the quotas", "the disk lane took no more work");
        }
        self.broadcast(cx, &InputKind::Quota(observation));
    }
}

impl Shared {
    /// Reads the quotas once, on the disk lane ahead of the first folder's logs; whether this was that once.
    pub(super) fn read_quotas(&mut self, back: &Back) -> bool {
        if std::mem::replace(&mut self.read, true) {
            return false;
        }
        let back = back.clone();
        let queued = ide_core::lane::DISK.try_run(move || {
            let quotas = store::load_quotas(&store::base(), super::clock::wall_now());
            back.deliver(Delivery::Books(BookNews::Quotas(Box::new(quotas))));
        });
        if queued.is_err() {
            ide_core::diag::report("reading the quotas", "the disk lane took no more work");
        }
        true
    }
}

/// What an earlier run kept of the folder `root` in `project`. Blocks.
fn kept(root: &Path, project: &Path, wall: u64) -> Kept {
    let (logs, mut problems) = store::read_logs(project);
    let (confirmations, unconfirmed) = store::load_confirmations(project, wall);
    let (dates, undated) = store::load_dates(project, wall);
    problems.extend(unconfirmed);
    problems.extend(undated);
    let (drafts, unread) = super::drafts::read(project);
    problems.extend(unread);
    Kept {
        logs,
        problems,
        confirmations,
        dates,
        taken: logged_orders(&store::orders(project)),
        drafts,
        repository: super::lanes::repository_of(root),
    }
}

/// The factory the `logs` make; what is wrong with them is reported.
fn restored(defaults: &UserDefaults, confirmations: &Confirmations, logs: &[String], now: Stamp) -> Restored {
    let first = Rules::new(defaults, None, confirmations);
    let restored = Factory::restore(ide_factory::Stage::One, first, logs, now);
    for problem in &restored.problems {
        ide_core::diag::report(
            "restoring an order log",
            format!(
                "log {}: cut {}, unreadable {}, newer {}, stopped at line {}",
                problem.log,
                problem.cut,
                problem.unreadable,
                problem.newer,
                problem.stopped_at.unwrap_or_default()
            ),
        );
    }
    restored
}

/// The orders whose log is in `folder`, readable or not.
fn logged_orders(folder: &Path) -> BTreeSet<OrderId> {
    let what = "listing the order logs";
    ide_core::diag::unless_missing(what, folder, std::fs::read_dir(folder))
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = ide_core::diag::unless_missing(what, folder, entry)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".jsonl").map(|id| OrderId(id.to_string()))
        })
        .collect()
}
