//! The self-test's one way into the Leitstand: the scripted sessions and agent paths it plays instead of real ones,
//! and what it reads of orders, intake, sessions and the wake lock (R12), as plain data.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ide_factory::routing::{Agent, AgentStatus};
use ide_factory::{Effect, OrderId, Role};
use ide_session::{Script, SessionId};

pub use crate::selftest_probe::WakeLock;
use crate::{Found, Host, Leitstand};

/// Lets every session an order starts from now on play `script`, or start the agent's CLI again with `None`.
pub fn use_script(leitstand: &Leitstand, script: Option<Script>) {
    leitstand.use_script(script);
}

/// Lets the sessions of each order title and role play their own script, an empty title standing for every order; an
/// empty map lets them play the one of `use_script` again.
pub fn use_scripts(leitstand: &Leitstand, scripts: BTreeMap<(String, Role), Script>) {
    leitstand.use_scripts(scripts);
}

/// Lets every folder whose factory starts from now on hear of `agents` as the paths there are, or look for them again
/// with `None`.
pub fn use_agents(leitstand: &Leitstand, agents: Option<BTreeMap<Agent, AgentStatus>>) {
    leitstand.use_agents(agents);
}

/// The texts of the prompts the sessions of `order` were sent so far.
pub fn prompts_of(leitstand: &Leitstand, order: &OrderId) -> Vec<String> {
    leitstand.prompts_of(order)
}

/// Whether the factory of `root` has gate commands, once it read the folder's workflow file.
pub fn has_gates(leitstand: &Leitstand, root: &Path) -> bool {
    leitstand.has_gates(root)
}

/// The results the builder of `order` got for the checks it asked for, oldest first, each with its exit code in the
/// first line.
pub fn desk_answers(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Vec<String> {
    leitstand.desk_answers(root, order)
}

/// Writes `logs`, each an order's id and its log's lines, where the factory of `root` reads them when it starts.
pub fn seed_logs(leitstand: &Leitstand, root: &Path, logs: &[(OrderId, String)]) -> std::io::Result<()> {
    leitstand.seed_logs(root, logs)
}

/// What the self-test sees of the wake lock (E169, R12).
pub fn wake_lock(leitstand: &Leitstand) -> WakeLock {
    leitstand.wake_lock()
}

/// Tells every folder that the Mac goes to sleep or woke up, as the workspace's notifications do (E168).
pub fn simulate_sleep(leitstand: &Leitstand, cx: &dyn Host, asleep: bool) {
    leitstand.simulate_sleep(cx, asleep);
}

/// The wall clock when this run of the app started.
pub fn started_at(leitstand: &Leitstand) -> u64 {
    leitstand.started_at()
}

/// The ids of the orders of `root`'s factory.
pub fn order_ids(leitstand: &Leitstand, root: &Path) -> Vec<OrderId> {
    leitstand.order_ids(root)
}

/// The entries of the log of `order` of `root` as they are on disk now.
pub fn order_log(leitstand: &Leitstand, root: &Path, order: &OrderId) -> Vec<ide_factory::log::LogEntry> {
    leitstand.order_log(root, order)
}

/// Reads the issues of every folder whose intake applies, as the next round would.
pub fn read_issues_now(leitstand: &Leitstand) {
    leitstand.read_issues_now();
}

/// Whether intake from issues applies to `root`: its workflow file asks for it and the user confirmed it.
pub fn takes_issues(leitstand: &Leitstand, root: &Path) -> bool {
    leitstand.takes_issues(root)
}

/// Whether a read of `root`'s issues, or of the issue of one of its orders, is on its way.
pub fn reading_issues(leitstand: &Leitstand, root: &Path) -> bool {
    leitstand.reading_issues(root)
}

/// Whether a rate limit holds the reads of `root` back now.
pub fn issues_held(leitstand: &Leitstand, root: &Path) -> bool {
    leitstand.issues_held(root)
}

/// The pages of the issues `root` took in as orders, as kept on this Mac.
pub fn issues_taken(leitstand: &Leitstand, root: &Path) -> BTreeSet<String> {
    leitstand.issues_taken(root)
}

/// Carries out publishing's `effect` for the folder `root`, as a step of its factory would ask for it.
pub fn publish_now(leitstand: &Leitstand, root: &Path, effect: Effect) {
    leitstand.publish_now(root, effect);
}

/// Starts a builder's session of the order `order` titled `title` in `folder`, the order's worktree, that plays
/// `script`; its id.
pub fn start_scripted(
    leitstand: &Leitstand,
    folder: &Path,
    order: &str,
    title: &str,
    script: Script,
) -> Option<SessionId> {
    leitstand.start_scripted(folder, order, title, script)
}

/// Session `id` as its AI tab shows it, which the self-test opens as "Sitzung öffnen" does for an order's session.
pub fn session_found(leitstand: &Leitstand, id: SessionId) -> Option<Found> {
    leitstand.session_found(id)
}

/// Whether session `id` still runs, and how many views follow its feed besides the runtime.
pub fn session_followers(leitstand: &Leitstand, id: SessionId) -> Option<(bool, usize)> {
    leitstand.session_followers(id)
}

/// Ends session `id` and lets it go, as the end of its order does.
pub fn end_session(leitstand: &Leitstand, id: SessionId) {
    leitstand.end_session(id);
}
