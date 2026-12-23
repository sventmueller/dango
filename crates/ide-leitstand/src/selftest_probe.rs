//! The self-test's hooks of the Leitstand: the scripted session its orders start instead of an agent's CLI, one for
//! every session or one per order title and role, the paths it reports as ready instead of looking for them (F61),
//! and what the self-test reads of the wake lock (R12).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;

use ide_factory::log::LogEntry;
use ide_factory::routing::{Agent, AgentStatus};
use ide_factory::{OrderId, Role};
use ide_session::Script;

use super::{Host, Leitstand, desk, diff_reads, store};

/// What the self-test set, and what it reads.
#[derive(Default)]
pub(crate) struct Probe {
    script: RefCell<Option<Script>>,
    /// Scripts by order title and role; an empty title stands for every order.
    scripts: RefCell<BTreeMap<(String, Role), Script>>,
    agents: RefCell<Option<BTreeMap<Agent, AgentStatus>>>,
    /// Whether a factory asked for the wake lock since the self-test started.
    wake_asked: Cell<bool>,
    /// The text of every prompt an order's session was sent, with its order.
    prompts: RefCell<Vec<(OrderId, String)>>,
}

impl Probe {
    /// The script a new session of `role` for the order titled `title` plays, while one is set: its own, else the
    /// role's for every order, else the one for every session.
    pub(super) fn script_for(&self, title: &str, role: Role) -> Option<Script> {
        let scripts = self.scripts.borrow();
        scripts
            .get(&(title.to_string(), role))
            .or_else(|| scripts.get(&(String::new(), role)))
            .cloned()
            .or_else(|| self.script.borrow().clone())
    }

    /// The paths a folder's factory hears of, while the self-test sets them.
    pub(super) fn agents(&self) -> Option<BTreeMap<Agent, AgentStatus>> {
        self.agents.borrow().clone()
    }

    /// The order's session was sent `text`.
    pub(super) fn note_prompt(&self, order: Option<&OrderId>, text: &str) {
        if let Some(order) = order {
            self.prompts.borrow_mut().push((order.clone(), text.to_string()));
        }
    }

    /// A factory asked to hold the wake lock, or to let it go.
    pub(super) fn note_wake(&self, hold: bool) {
        if hold {
            self.wake_asked.set(true);
        }
    }
}

/// Lets every session an order starts from now on play `script`, or start the agent's CLI again with `None`.
pub fn use_script(leitstand: &Leitstand, script: Option<Script>) {
    *leitstand.probe.script.borrow_mut() = script;
}

/// Lets the sessions of each order title and role play their own script, an empty title standing for every order;
/// an empty map lets them play the one of `use_script` again.
pub fn use_scripts(leitstand: &Leitstand, scripts: BTreeMap<(String, Role), Script>) {
    *leitstand.probe.scripts.borrow_mut() = scripts;
}

/// The texts of the prompts the sessions of `order` were sent so far.
pub fn prompts_of(leitstand: &Leitstand, order: &OrderId) -> Vec<String> {
    let prompts = leitstand.probe.prompts.borrow();
    prompts
        .iter()
        .filter(|(o, _)| o == order)
        .map(|(_, text)| text.clone())
        .collect()
}

/// Lets every folder whose factory starts from now on hear of `agents` as the paths there are, or look for them
/// again with `None`.
pub fn use_agents(leitstand: &Leitstand, agents: Option<BTreeMap<Agent, AgentStatus>>) {
    *leitstand.probe.agents.borrow_mut() = agents;
}

/// Whether the factory of `root` has gate commands, once it read the folder's workflow file.
pub fn has_gates(leitstand: &Leitstand, root: &Path) -> bool {
    let folders = leitstand.folders.borrow();
    folders.get(root).is_some_and(|f| f.factory.rules().has_gates())
}

/// The results the builder of `order` got for the checks it asked for, oldest first, each with its exit code in the
/// first line.
pub fn desk_answers(root: &Path, order: &OrderId) -> Vec<String> {
    let order_desk = store::desk(&store::project(&store::base(), root), order);
    let Ok(files) = std::fs::read_dir(desk::answers(&order_desk)) else {
        return Vec::new();
    };
    let mut answers: Vec<_> = files
        .flatten()
        .filter(|file| file.path().extension().is_some_and(|e| e == "txt"))
        .filter_map(|file| {
            let at = file.metadata().and_then(|m| m.modified()).ok()?;
            Some((at, std::fs::read_to_string(file.path()).ok()?))
        })
        .collect();
    answers.sort();
    answers.into_iter().map(|(_, text)| text).collect()
}

/// Writes `logs`, each an order's id and its log's lines, where the factory of `root` reads them when it starts.
pub fn seed_logs(root: &Path, logs: &[(OrderId, String)]) -> std::io::Result<()> {
    let project = store::project(&store::base(), root);
    for (order, text) in logs {
        let file = store::log_file(&project, order);
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, text)?;
    }
    Ok(())
}

/// What the leitstand-test sees of the wake lock (E169, R12).
pub fn wake_lock(leitstand: &Leitstand) -> WakeLock {
    let shared = leitstand.shared.borrow();
    WakeLock {
        asked: leitstand.probe.wake_asked.get(),
        requested: shared.power.requested(),
        activity: shared.power.holds(),
    }
}

/// Tells every folder that the Mac goes to sleep or woke up, as the workspace's notifications do (E168).
pub fn simulate_sleep(leitstand: &Leitstand, cx: &dyn Host, asleep: bool) {
    leitstand.sleep(cx, asleep);
}

/// The wall clock when this run of the app started.
pub fn started_at(leitstand: &Leitstand) -> u64 {
    leitstand.clock.run()
}

/// The ids of the orders of `root`'s factory.
pub fn order_ids(leitstand: &Leitstand, root: &Path) -> Vec<OrderId> {
    leitstand
        .folders
        .borrow()
        .get(root)
        .map(|f| f.factory.orders().map(|o| o.id().clone()).collect())
        .unwrap_or_default()
}

/// How many hunks the tab of `order` offers, once they were read for the diff the order holds now.
pub fn hunks_read(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Option<usize> {
    let key = leitstand.with_order(root, order, diff_reads::key)?;
    let folders = leitstand.folders.borrow();
    let diff = folders.get(root)?.diffs.of(order, &key)?;
    diff.read.as_ref().map(|(sections, _)| sections.len())
}

/// The entries of the log of `order` of `root` as they are on disk now.
pub fn order_log(root: &Path, order: &OrderId) -> Vec<LogEntry> {
    let project = store::project(&store::base(), root);
    std::fs::read_to_string(store::log_file(&project, order))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// What the self-test sees of the wake lock.
#[derive(Debug, Clone, Copy)]
pub struct WakeLock {
    /// A factory asked to hold it since the self-test started.
    pub asked: bool,
    /// A factory holds it now.
    pub requested: bool,
    /// The activity that keeps the Mac awake is held, which a self-test never does.
    pub activity: bool,
}
