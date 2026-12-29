//! The thread that lowers what agents start (see `priority::lower_agent_commands`) and forgets the trees of agents that
//! are gone. It runs only while there is an agent, so an app that has none left is never woken by it.

use std::collections::HashSet;
use std::time::Duration;

use ide_core::LockIgnoringPoison;

use super::repair::Locked;
use super::{Kind, Shared, Supervisor};

/// How often the commands agents started are looked for.
const GOVERN_EVERY: Duration = Duration::from_secs(1);

impl Supervisor {
    /// Starts the thread, which `Register::governed` says runs.
    pub(super) fn govern(&self) {
        let register = std::sync::Arc::downgrade(&self.register);
        let started = ide_core::thread::detach("agent-commands", move || {
            ide_core::priority::set_qos(ide_core::priority::Qos::Utility);
            let mut lowered = HashSet::new();
            while register.upgrade().is_some_and(|register| look(&register, &mut lowered)) {
                std::thread::sleep(GOVERN_EVERY);
            }
        });
        if let Err(unstarted) = started {
            self.register.0.locked().governed = false;
            ide_core::diag::report("lowering agent commands", unstarted.error);
        }
    }
}

/// Lowers what the agents of `register` started since the last look; false once no agent and nothing an agent left is
/// there, after which the next agent starts the thread anew.
fn look(register: &Shared, lowered: &mut HashSet<u32>) -> bool {
    let trees: Vec<_> = {
        let state = register.0.locked();
        state.agent_trees.iter().map(|(&id, tree)| (id, tree.clone())).collect()
    };
    let processes = ide_core::system::Processes::now();
    let gone: Vec<_> = trees
        .into_iter()
        .filter_map(|(id, tree)| {
            let mut tree = tree.lock_ignoring_poison();
            tree.refresh_from(&processes);
            tree.empty().then_some(id)
        })
        .collect();
    let agents: Vec<u32> = {
        let mut state = register.0.locked();
        for id in gone {
            state.agent_trees.remove(&id);
        }
        let governed = |kind: Kind| matches!(kind, Kind::Agent | Kind::AgentCommand);
        if state.agent_trees.is_empty() && !state.entries.values().any(|entry| governed(entry.info.kind)) {
            state.governed = false;
            return false;
        }
        let agents = state.entries.values().filter(|entry| entry.info.kind == Kind::Agent);
        agents.map(|entry| entry.info.pid).collect()
    };
    if !agents.is_empty() || !lowered.is_empty() {
        crate::priority::lower_agent_commands(&processes, &agents, lowered);
    }
    true
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    #[test]
    fn the_thread_rests_once_no_agent_is_left_and_starts_again_with_the_next() {
        let supervisor = Supervisor::new();
        let governed = || supervisor.register.0.locked().governed;
        for kind in [Kind::Agent, Kind::AgentCommand] {
            let mut agent = Command::new("/bin/cat");
            agent.stdin(Stdio::piped()).stdout(Stdio::null());
            let spawned = supervisor.spawn(agent, kind, "agent").unwrap();
            assert!(governed());
            assert!(look(&supervisor.register, &mut HashSet::new()), "{kind:?} runs");
            assert!(governed());
            drop(spawned.stdin);
            assert!(supervisor.wait(spawned.id, Duration::from_secs(10)).is_some());
            assert!(!look(&supervisor.register, &mut HashSet::new()), "{kind:?} ended");
            assert!(!governed() && !supervisor.has_managed_processes());
        }
    }
}
